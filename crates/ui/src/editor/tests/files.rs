//! The commands of the files (RS-13, UI-13, UI-23, docs/decisions/0147, 0174) by themselves, as another plugin or an agent
//! runs them: what they answer, what they never touch — what is out of the project, by `..` and through a link, what is
//! there already —, and the tabs when a file moves while something is on its way to it. What the menu of the window Project
//! does with them is in `crates/app/tests/tool_windows/files.rs`.

use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    sync::{Arc, Mutex},
};

use rune::{Key, Runtime};
use webcyclone_core::{
    TrustLevel,
    api::{
        BoxFuture, Handlers, Plugin,
        commands::Argument,
        document_handler::DocumentHandler,
        documents::{DocumentEvent, Documents as _},
        errors::ApiError,
        listeners::{DocumentListener, ProjectListener},
        project::{ChangeKind, ProjectEvent},
        project_handler::ProjectHandler,
    },
    writes,
};

use super::{answer_of, documents, open, primary, typed, window};
use crate::{
    editor::{
        files::{
            COPY_FILE, CREATE_DIRECTORY, CREATE_FILE, DELETE_FILE, MOVE_FILE, OTHERS, REVEAL_FILE,
            TO,
            question::{DELETE_ID, DETAIL_ID, QUESTION_ID, is_asked},
        },
        history,
        plugin::PATH,
        tab::OnDisk,
    },
    testing::{TestProject, click, element_text, headless, settle, wait_until},
    window::State,
};

/// Without the saves by themselves.
fn project() -> TestProject {
    TestProject::new()
        .settings("[editor]\nautosave = false\n")
        .file("a.ts", "let a;\n")
        .file("lib/b.ts", "let b;\n")
}

/// A window whose project does not watch the disk: what the plugins hear is what the commands say.
fn window_without_the_watch(project: &TestProject) -> Runtime<State> {
    let mut startup = project.startup();
    startup.watch_the_disk = false;
    let mut rt = headless(State::opening(startup, None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    settle(&mut rt, 1);
    rt
}

/// The answer of a command: the code of its error.
fn ran(rt: &mut Runtime<State>, command: &str, args: &[(&str, &str)]) -> Result<(), String> {
    let args = args
        .iter()
        .map(|(name, value)| Argument::new(*name, *value));
    let calls = rt.state.project.as_ref().expect("a project").calls.clone();
    let call = calls.run_command_by_person(command, args.collect());
    answer_of(rt, call.expect("the command is registered")).map_err(|error: ApiError| error.code)
}

fn moved(rt: &mut Runtime<State>, from: &str, to: &str) -> Result<(), String> {
    ran(rt, MOVE_FILE, &[(PATH, from), (TO, to)])
}

fn copied(rt: &mut Runtime<State>, from: &str, to: &str) -> Result<(), String> {
    ran(rt, COPY_FILE, &[(PATH, from), (TO, to)])
}

fn code(code: &str) -> Result<(), String> {
    Err(code.to_owned())
}

fn cards(rt: &Runtime<State>) -> Vec<String> {
    let cards = rt.state.shell.cards.commands.iter();
    cards.map(|card| card.text.clone()).collect()
}

/// Every file, directory and link below a directory, with the texts of the files.
fn all_of(directory: &std::path::Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut waiting = vec![directory.to_owned()];
    while let Some(path) = waiting.pop() {
        for entry in fs::read_dir(&path).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(directory).unwrap().display().to_string();
            let metadata = path.symlink_metadata().unwrap();
            if metadata.is_symlink() {
                let to = fs::read_link(&path).unwrap();
                found.push(format!("{name} -> {}", to.display()));
            } else if metadata.is_dir() {
                found.push(format!("{name}/"));
                waiting.push(path);
            } else {
                found.push(format!(
                    "{name}: {}",
                    fs::read_to_string(&path).unwrap().trim()
                ));
            }
        }
    }
    found.sort();
    found
}

/// Hears what happens to the files and to the documents of the project.
#[derive(Clone, Default)]
struct Heard(Arc<Mutex<Vec<String>>>);

impl Heard {
    fn register(rt: &Runtime<State>) -> Self {
        let heard = Self::default();
        let listeners = vec![
            ProjectListener { file_changes: true }.into(),
            DocumentListener {
                languages: Vec::new(),
                selections: true,
            }
            .into(),
        ];
        let plugin = Plugin {
            handlers: Handlers {
                project_handler: Some(Arc::new(heard.clone())),
                document_handler: Some(Arc::new(heard.clone())),
                ..Handlers::default()
            },
            ..webcyclone_core::testing::plugin("heard", listeners)
        };
        let project = rt.state.project.as_ref().expect("a project");
        let registered = project.registry.register(plugin, TrustLevel::BuiltIn);
        registered.expect("the listener");
        heard
    }

    fn say(&self, said: String) {
        self.0.lock().unwrap().push(said);
    }

    fn has(&self, said: &str) -> bool {
        self.0.lock().unwrap().iter().any(|heard| heard == said)
    }
}

impl ProjectHandler for Heard {
    fn event(&self, event: ProjectEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        if let ProjectEvent::FilesChanged(changes) = event {
            let by = match webcyclone_core::is_for_agent() {
                true => "agent: ",
                false => "",
            };
            let said = changes.iter().map(|change| {
                let kind = match change.kind {
                    ChangeKind::Created => "created",
                    ChangeKind::Changed => "changed",
                    ChangeKind::Deleted => "deleted",
                };
                format!("{kind} {}", change.path)
            });
            self.say(format!("{by}{}", said.collect::<Vec<_>>().join(", ")));
        }
        Box::pin(async { Ok(()) })
    }
}

impl DocumentHandler for Heard {
    fn event(&self, event: DocumentEvent) -> BoxFuture<'_, Result<(), ApiError>> {
        match event {
            DocumentEvent::Opened(document) => {
                self.say(format!("opened {} {}", document.path, document.language));
            }
            DocumentEvent::Closed(path) => self.say(format!("closed {path}")),
            DocumentEvent::SelectionChanged(active) => self.say(format!("caret {}", active.path)),
            _ => {}
        }
        Box::pin(async { Ok(()) })
    }
}

/// RS-13, UI-13: a file and a directory are made with the directories above them; the plugins hear of the first thing
/// that is new, an agent as an agent. What is there is not written over, and nothing without a name is made.
#[test]
fn rs13_ui13_create_makes_what_is_not_there() {
    let project = project();
    let mut rt = window_without_the_watch(&project);
    let heard = Heard::register(&rt);
    let make =
        |rt: &mut Runtime<State>, command: &str, path: &str| ran(rt, command, &[(PATH, path)]);
    assert_eq!(make(&mut rt, CREATE_FILE, "new/deep/c.ts"), Ok(()));
    assert_eq!(rt.state.editor.front().unwrap().name, "new/deep/c.ts");
    webcyclone_core::testing::eventually(|| heard.has("created new"));
    let made = webcyclone_core::for_agent(|| make(&mut rt, CREATE_DIRECTORY, "lib/x/y"));
    assert_eq!(made, Ok(()));
    webcyclone_core::testing::eventually(|| heard.has("agent: created lib/x"));

    let before = all_of(project.root());
    for (command, path, expected) in [
        (CREATE_FILE, "a.ts", "editor.exists"),
        (CREATE_FILE, "lib", "editor.exists"),
        (CREATE_DIRECTORY, "a.ts", "editor.exists"),
        (CREATE_DIRECTORY, "lib", "editor.exists"),
        (CREATE_FILE, "", "project.invalid-path"),
        (CREATE_DIRECTORY, "", "project.invalid-path"),
        (CREATE_FILE, "a.ts/c.ts", "editor.exists"),
    ] {
        assert_eq!(
            make(&mut rt, command, path),
            code(expected),
            "{command} {path:?}"
        );
    }
    assert_eq!(all_of(project.root()), before);
    assert_eq!(rt.state.editor.tabs.len(), 1);
}

/// RS-13, UI-23: nothing is written over by Copy and by Move, the root and what is not there stay as they are, and a
/// directory does not go into itself. The person reads one card for each.
#[test]
fn rs13_ui23_nothing_is_written_over() {
    let project = project().file("lib/a.ts", "mine\n");
    let mut rt = window(&project);
    let before = all_of(project.root());
    for (from, to, expected) in [
        ("a.ts", "lib/a.ts", "editor.exists"),
        ("a.ts", "lib", "editor.exists"),
        ("lib", "a.ts", "editor.exists"),
        ("lib", "lib/in/it", "editor.into-itself"),
        ("a.ts", "a.ts", "editor.into-itself"),
        ("gone.ts", "b.ts", "project.not-found"),
        ("a.ts", "gone/a.ts", "project.not-found"),
        ("", "lib/root", "editor.project-root"),
        ("a.ts", "", "editor.project-root"),
    ] {
        for go in [copied, moved] {
            assert_eq!(go(&mut rt, from, to), code(expected), "{from:?} to {to:?}");
            settle(&mut rt, 2);
            // The one of the command and the one of whoever ran it have the same words.
            assert_eq!(cards(&rt).len(), 1, "{:?}", cards(&rt));
            rt.state.shell.cards.commands.clear();
        }
    }
    let deleted = ran(&mut rt, DELETE_FILE, &[(PATH, "")]);
    assert_eq!(deleted, code("editor.project-root"));
    let deleted = ran(&mut rt, DELETE_FILE, &[(PATH, "gone.ts")]);
    assert_eq!(deleted, code("project.not-found"));
    assert!(!is_asked(&rt.state));
    assert_eq!(all_of(project.root()), before);
}

/// RS-13: no path leads out of the project: not by `..`, not an absolute one, not through a directory that is a link to
/// another place. Nothing there is made, copied, moved, deleted or shown.
#[test]
fn rs13_no_path_leads_out_of_the_project() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret"), "s\n").unwrap();
    fs::create_dir(outside.path().join("sub")).unwrap();
    let project = project();
    symlink(outside.path(), project.root().join("out")).unwrap();
    let mut rt = window(&project);
    let (inside, there) = (all_of(project.root()), all_of(outside.path()));
    let absolute = outside.path().join("secret").display().to_string();
    let ways = ["../secret", "lib/../../secret", &absolute, "out/secret"];
    for way in ways {
        let new = format!("{way}-new");
        let below = format!("{way}-dir/new");
        let asked: [(&str, Vec<(&str, &str)>); 8] = [
            (CREATE_FILE, vec![(PATH, &new)]),
            (CREATE_DIRECTORY, vec![(PATH, &below)]),
            (COPY_FILE, vec![(PATH, way), (TO, "mine")]),
            (COPY_FILE, vec![(PATH, "a.ts"), (TO, &new)]),
            (MOVE_FILE, vec![(PATH, way), (TO, "mine")]),
            (MOVE_FILE, vec![(PATH, "a.ts"), (TO, &new)]),
            (DELETE_FILE, vec![(PATH, way)]),
            (REVEAL_FILE, vec![(PATH, way)]),
        ];
        for (command, args) in asked {
            let answer = ran(&mut rt, command, &args);
            assert_eq!(answer, code("project.outside-root"), "{command} {args:?}");
        }
    }
    let deeper = ran(&mut rt, CREATE_FILE, &[(PATH, "out/sub/new")]);
    assert_eq!(deeper, code("project.outside-root"));
    assert!(!is_asked(&rt.state));
    assert_eq!(all_of(project.root()), inside);
    assert_eq!(all_of(outside.path()), there);
    assert!(project.revealed().is_empty());
}

/// RS-13: a link is moved, copied and deleted as a link, never what it leads to; a link inside the project is a way as
/// any other.
#[test]
fn rs13_a_link_goes_as_a_link() {
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("kept"), "k\n").unwrap();
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = project();
    symlink(outside.path(), project.root().join("out")).unwrap();
    symlink("lib", project.root().join("near")).unwrap();
    let mut rt = window(&project);
    let there = all_of(outside.path());
    assert_eq!(copied(&mut rt, "out", "lib/copy"), Ok(()));
    assert_eq!(moved(&mut rt, "out", "lib/moved"), Ok(()));
    for link in ["lib/copy", "lib/moved"] {
        let to = fs::read_link(project.root().join(link)).unwrap();
        assert_eq!(to, outside.path(), "{link}");
    }
    assert_eq!(ran(&mut rt, DELETE_FILE, &[(PATH, "lib/moved")]), Ok(()));
    settle(&mut rt, 30);
    click(&mut rt, DELETE_ID);
    wait_until(&mut rt, "the link is in the Trash", |_| {
        !trashed.trashed().is_empty()
    });
    assert_eq!(all_of(outside.path()), there);
    assert_eq!(moved(&mut rt, "a.ts", "near/a.ts"), Ok(()));
    assert!(project.root().join("lib/a.ts").is_file());
}

/// RS-13, UI-23: a directory is copied with all that it has: empty directories, links as links, the bits of a program.
#[test]
fn rs13_ui23_a_directory_is_copied_with_what_it_has() {
    let project = project().file("lib/run.sh", "#!/bin/sh\n");
    let lib = project.root().join("lib");
    fs::set_permissions(lib.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir_all(lib.join("empty/deeper")).unwrap();
    symlink("b.ts", lib.join("link")).unwrap();
    let mut rt = window_without_the_watch(&project);
    let heard = Heard::register(&rt);
    let source = all_of(&lib);
    assert_eq!(copied(&mut rt, "lib", "copy"), Ok(()));
    assert_eq!(all_of(&project.root().join("copy")), source);
    assert_eq!(all_of(&lib), source);
    let mode = fs::metadata(project.root().join("copy/run.sh")).unwrap();
    assert_eq!(mode.permissions().mode() & 0o777, 0o755);
    webcyclone_core::testing::eventually(|| heard.has("created copy"));
}

/// RS-13: a copy that stops in the middle says how much of it is there, and what is there stays.
#[test]
fn rs13_a_copy_in_part_says_so() {
    let project = project().file("lib/c.ts", "let c;\n");
    let unreadable = project.root().join("lib/c.ts");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();
    let mut rt = window(&project);
    assert_eq!(copied(&mut rt, "lib", "copy"), code("editor.partly-done"));
    settle(&mut rt, 2);
    let said = "2 of the 3 files and directories of `lib` are copied to `copy`, the rest is not: `";
    let card = &cards(&rt)[0];
    assert!(card.contains(said), "{card}");
    assert!(
        card.contains("lib/c.ts` cannot be read: Permission denied"),
        "{card}"
    );
    assert!(!writes::is_refused(), "no refusal of this process");
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(all_of(&project.root().join("copy")), ["b.ts: let b;"]);
}

/// RS-13, REL-1: a write that the system refuses for a while is tried again for longer than a command may take: whoever
/// ran the command hears that it did not answer, and the file moves all the same, with its tab.
#[test]
fn rs13_a_move_that_is_refused_for_a_while_is_made() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let _refusal = writes::refuse_times(project.root(), 1, 1);
    assert_eq!(moved(&mut rt, "a.ts", "lib/a.ts"), code("call.timeout"));
    wait_until(&mut rt, "the tab follows", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "lib/a.ts")
    });
    assert!(project.root().join("lib/a.ts").exists());
    assert!(!project.root().join("a.ts").exists());
}

/// Runs `editor.move-file` of `a.ts` to `lib/a.ts` as the window Project does, without waiting; its first try is refused,
/// and `meanwhile` happens before the next one. Returns what the card says of the end.
fn moved_with_a_pause(
    project: &TestProject,
    rt: &mut Runtime<State>,
    meanwhile: impl FnOnce(),
) -> String {
    let refused_before = writes::Refusal::calls().len();
    let _refusal = writes::refuse_times(project.root(), 1, 1);
    let args = vec![Argument::new(PATH, "a.ts"), Argument::new(TO, "lib/a.ts")];
    let runner = &rt.state.project.as_ref().expect("a project").runner;
    runner.execute_by_person(MOVE_FILE.into(), args).unwrap();
    wait_until(rt, "the first try", |_| {
        writes::Refusal::calls().len() > refused_before
    });
    meanwhile();
    let said = |s: &State| {
        let mut cards = s.shell.cards.commands.iter().map(|card| card.text.clone());
        // The other one says that the command did not answer in time.
        cards.find(|text| !text.contains("did not answer within"))
    };
    wait_until(rt, "the end of the tries", |s| said(s).is_some());
    said(&rt.state).unwrap()
}

/// RS-13: what another program put at the new path while the system refused the first try is not written over.
#[test]
fn rs13_what_appears_meanwhile_is_not_written_over() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let other = project.root().join("lib/a.ts");
    let card = moved_with_a_pause(&project, &mut rt, || fs::write(&other, "other\n").unwrap());
    assert!(card.contains("nothing is written over"), "{card}");
    assert_eq!(fs::read_to_string(&other).unwrap(), "other\n");
    let mine = fs::read_to_string(project.root().join("a.ts"));
    assert_eq!(mine.unwrap(), "let a;\n");
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
}

/// RS-13: nor does a file leave the project when its directory became a link to another place meanwhile.
#[test]
fn rs13_a_directory_that_becomes_a_link_meanwhile_leads_nowhere() {
    let outside = tempfile::tempdir().unwrap();
    let project = project();
    let mut rt = window(&project);
    let lib = project.root().join("lib");
    let card = moved_with_a_pause(&project, &mut rt, || {
        fs::rename(&lib, project.root().join("lib-before")).unwrap();
        symlink(outside.path(), &lib).unwrap();
    });
    assert!(card.contains("leads out of the project"), "{card}");
    assert_eq!(all_of(outside.path()), [""; 0]);
    assert!(project.root().join("a.ts").exists());
}

/// RS-13: right after the move, before the window draws, `documents` has what was typed last under the new name and gives
/// that document as the active one.
#[test]
fn rs13_ui23_the_document_that_moved_is_the_active_one_at_once() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = rt.state.editor.front().unwrap().id;
    let documents = documents(&rt);
    rt.update(|s, _| {
        s.editor.tab_mut(id).unwrap().edit.insert("x");
        super::super::files::tabs::follow_the_move(&mut s.editor, "a.ts", "lib/a.ts");
        let active = documents.active().expect("an active document");
        assert_eq!(active.path, "lib/a.ts");
        assert_eq!(documents.text("lib/a.ts".into()).unwrap().text, "xlet a;\n");
    });
}

/// RS-13, UI-23: a tab follows its file: the plugins hear that the document was closed and that another one was opened, in
/// the language of the new name, and where its caret is; `documents` knows it by the new name only.
#[test]
fn rs13_ui23_a_tab_follows_its_file() {
    let project = project().file("c.ts", "let c;\n");
    let mut rt = window_without_the_watch(&project);
    open(&mut rt, "c.ts");
    open(&mut rt, "a.ts");
    let heard = Heard::register(&rt);
    let version = documents(&rt).text("a.ts".into()).unwrap().version;
    typed(&mut rt, "x");
    assert_eq!(moved(&mut rt, "a.ts", "lib/a.md"), Ok(()));
    settle(&mut rt, 2);
    let tab = rt.state.editor.front().unwrap();
    assert_eq!((&*tab.name, &*tab.language), ("lib/a.md", "markdown"));
    assert_eq!(tab.edit.text, "xlet a;\n");
    assert!(tab.is_modified());
    let told = documents(&rt).text("lib/a.md".into()).unwrap();
    assert_eq!(told.text, "xlet a;\n");
    assert!(told.version > version);
    assert_eq!(documents(&rt).text("a.ts".into()), None);
    let active = documents(&rt).active().unwrap();
    assert_eq!(active.path, "lib/a.md");
    webcyclone_core::testing::eventually(|| heard.has("caret lib/a.md"));
    webcyclone_core::testing::eventually(|| heard.has("created lib/a.md, deleted a.ts"));
    let heard = heard.0.lock().unwrap().clone();
    let at = |said: &str| heard.iter().position(|heard| heard == said);
    let (closed, opened) = (at("closed a.ts"), at("opened lib/a.md markdown"));
    assert!(closed.is_some() && closed < opened, "{heard:?}");
    // The one that did not move is what it was.
    assert_eq!(rt.state.editor.named("c.ts").unwrap().edit.text, "let c;\n");
    rt.key(primary('z'));
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "let a;\n");
    assert!(!rt.state.editor.front().unwrap().is_modified());
}

/// RS-13, NAV-7, UI-3: Back, Recent Files and Reopen Closed Tab know a file that moved by its new name; the old one is no
/// closed tab.
#[test]
fn rs13_nav7_the_history_follows_a_file_that_moved() {
    let project = project().file("lib/c.ts", "let c;\n");
    let mut rt = window(&project);
    for path in ["lib/b.ts", "lib/c.ts", "a.ts"] {
        open(&mut rt, path);
    }
    let closed = rt.state.editor.named("lib/c.ts").unwrap().id;
    super::super::close(&mut rt.state.editor, closed);
    settle(&mut rt, 1);
    assert_eq!(moved(&mut rt, "lib", "src"), Ok(()));
    settle(&mut rt, 1);
    let recent = history::recent_files(&mut rt.state.editor);
    let recent: Vec<_> = recent.into_iter().map(|file| file.path).collect();
    assert_eq!(recent, ["src/c.ts", "src/b.ts"]);
    history::reopen_closed_tab(&mut rt.state.editor).unwrap();
    wait_until(&mut rt, "the closed tab is open again", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/c.ts")
    });
    let mut history = rt.state.editor.history.borrow_mut();
    history.heard(&DocumentEvent::Closed("a.ts".into()));
    drop(history);
    history::go(&mut rt.state.editor, history::Direction::Back).unwrap();
    settle(&mut rt, 2);
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
    history::go(&mut rt.state.editor, history::Direction::Back).unwrap();
    wait_until(&mut rt, "the place before", |s| {
        s.editor.front().is_some_and(|tab| tab.name == "src/c.ts")
    });
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13: the news that the file is gone may come before the one that it moved: the tab does not take it for deleted, nor
/// ask about a change of the disk.
#[test]
fn rs13_a_file_that_moved_is_not_deleted() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let id = rt.state.editor.front().unwrap().id;
    fs::rename(project.root().join("a.ts"), project.root().join("lib/a.ts")).unwrap();
    let watcher = &rt.state.project.as_ref().unwrap().watcher;
    watcher.saw(&project.root().join("a.ts"), false);
    wait_until(&mut rt, "the tab saw that its file is gone", |s| {
        s.editor.tab(id).unwrap().is_deleted()
    });
    rt.update(|s, _| {
        super::super::files::tabs::follow_the_move(&mut s.editor, "a.ts", "lib/a.ts");
    });
    settle(&mut rt, 5);
    let tab = rt.state.editor.tab(id).unwrap();
    assert!(!tab.is_deleted() && !tab.is_modified());
    assert!(tab.conflict.is_none());

    // A look at the old place that ends after the move says nothing of the new one.
    let news = super::super::News::Disk {
        tab: id,
        file: project.root().join("a.ts"),
        known: tab.on_disk.known(),
        now: Box::new(webcyclone_core::documents::Now::Missing),
    };
    super::super::heard(&mut rt.state, news);
    assert!(matches!(
        rt.state.editor.tab(id).unwrap().on_disk,
        OnDisk::File { .. }
    ));
}

/// RS-13, ED-5: a save that was on its way to the old place is made at the new one, and whoever waits for it hears of it;
/// the old file does not come back.
#[test]
fn rs13_ed5_a_save_follows_the_file() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    typed(&mut rt, "x");
    let id = rt.state.editor.front().unwrap().id;
    // The file goes before the save comes to it, as another thread of the core does it.
    fs::rename(project.root().join("a.ts"), project.root().join("lib/a.ts")).unwrap();
    let (answer, answered) = async_channel::bounded(1);
    super::super::save(&mut rt.state.editor, id, Some(answer));
    rt.update(|s, _| {
        super::super::files::tabs::follow_the_move(&mut s.editor, "a.ts", "lib/a.ts");
    });
    let file = project.root().join("lib/a.ts");
    wait_until(&mut rt, "the text is in the file", |_| {
        fs::read_to_string(&file).unwrap() == "xlet a;\n"
    });
    wait_until(&mut rt, "the tab is saved", |s| {
        !s.editor.tab(id).unwrap().is_modified()
    });
    assert_eq!(answered.try_recv(), Ok(Ok(())));
    assert!(!project.root().join("a.ts").exists());
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13: a file does not move onto the name of an open document whose own file is gone: the text of that tab would have
/// no name.
#[test]
fn rs13_a_file_does_not_take_the_name_of_an_open_document() {
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "lib/b.ts");
    open(&mut rt, "a.ts");
    fs::remove_file(project.root().join("lib/b.ts")).unwrap();
    assert_eq!(moved(&mut rt, "a.ts", "lib/b.ts"), code("editor.exists"));
    assert!(project.root().join("a.ts").exists());
    assert_eq!(rt.state.editor.tabs.len(), 2);
}

/// RS-13, UI-23: a file that is deleted leaves the history too, the ones next to it stay.
#[test]
fn rs13_ui23_a_deleted_file_leaves_the_history() {
    let trash = tempfile::tempdir().unwrap();
    let _trashed = writes::trash_into(trash.path());
    let project = project().file("lib.ts", "let l;\n");
    let mut rt = window_without_the_watch(&project);
    let heard = Heard::register(&rt);
    for path in ["lib/b.ts", "lib.ts", "a.ts"] {
        open(&mut rt, path);
    }
    assert_eq!(ran(&mut rt, DELETE_FILE, &[(PATH, "lib")]), Ok(()));
    settle(&mut rt, 30);
    click(&mut rt, DELETE_ID);
    wait_until(&mut rt, "the tab is closed", |s| {
        s.editor.named("lib/b.ts").is_none()
    });
    webcyclone_core::testing::eventually(|| heard.has("deleted lib"));
    let recent = history::recent_files(&mut rt.state.editor);
    let recent: Vec<_> = recent.into_iter().map(|file| file.path).collect();
    assert_eq!(recent, ["lib.ts"]);
    history::reopen_closed_tab(&mut rt.state.editor).unwrap();
    settle(&mut rt, 10);
    assert_eq!(rt.state.editor.tabs.len(), 2);
    assert_eq!(cards(&rt), [""; 0]);
}

/// RS-13: Space and Return of somebody who types on press no button of the question, and Return does not press Delete with
/// the focus on it either.
#[test]
fn rs13_typing_on_does_not_delete() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = project();
    let mut rt = window(&project);
    open(&mut rt, "a.ts");
    let space = Key::Text(" ".into());
    for keys in [
        vec![space, Key::Enter],
        vec![Key::Tab, Key::Tab, Key::Enter],
    ] {
        assert_eq!(ran(&mut rt, DELETE_FILE, &[(PATH, "a.ts")]), Ok(()));
        settle(&mut rt, 30);
        for key in keys {
            assert!(is_asked(&rt.state), "before {key:?}");
            rt.key(rune::KeyEvent {
                key,
                mods: rune::Mods::NONE,
            });
            settle(&mut rt, 3);
        }
        settle(&mut rt, 30);
        assert!(!is_asked(&rt.state), "Return closed it");
    }
    assert!(trashed.trashed().is_empty());
    assert_eq!(rt.state.editor.front().unwrap().edit.text, "let a;\n");
}

/// U10: several files and directories are asked about once and go together; what is in a directory that goes is not
/// counted, and nothing is asked when one of them is not there.
#[test]
fn u10_several_files_are_deleted_with_one_question() {
    let trash = tempfile::tempdir().unwrap();
    let trashed = writes::trash_into(trash.path());
    let project = project().file("c.ts", "let c;\n").file("d.ts", "let d;\n");
    let mut rt = window(&project);
    for path in ["lib/b.ts", "a.ts", "c.ts"] {
        open(&mut rt, path);
    }
    typed(&mut rt, "x");
    let several = |rt: &mut Runtime<State>, path: &str, others: &[&str]| {
        let others: Vec<String> = others.iter().map(ToString::to_string).collect();
        let args = vec![Argument::new(PATH, path), Argument::new(OTHERS, others)];
        let calls = rt.state.project.as_ref().expect("a project").calls.clone();
        let call = calls.run_command_by_person(DELETE_FILE, args);
        answer_of(rt, call.expect("the command")).map_err(|error: ApiError| error.code)
    };
    let missing = several(&mut rt, "a.ts", &["none.ts"]);
    assert_eq!(missing, code("project.not-found"));
    assert!(!is_asked(&rt.state));

    assert_eq!(
        several(&mut rt, "lib/b.ts", &["c.ts", "lib", "c.ts"]),
        Ok(())
    );
    settle(&mut rt, 30);
    let title = element_text(&rt, QUESTION_ID).unwrap_or_default();
    assert!(title.contains("Delete 2 files and directories?"), "{title}");
    let detail = element_text(&rt, DETAIL_ID).unwrap_or_default();
    assert!(detail.contains("c.ts, lib"), "{detail}");
    assert!(detail.contains("not saved in its open file"), "{detail}");
    click(&mut rt, DELETE_ID);
    wait_until(&mut rt, "their tabs are closed", |s| {
        s.editor.tabs.len() == 1
    });
    assert_eq!(rt.state.editor.front().unwrap().name, "a.ts");
    let root = project.root();
    assert_eq!(trashed.trashed(), [root.join("c.ts"), root.join("lib")]);
    assert!(root.join("a.ts").exists() && root.join("d.ts").exists());
    let cards = cards(&rt);
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert!(
        cards[0].contains("none.ts"),
        "only of the one that is not there"
    );
}

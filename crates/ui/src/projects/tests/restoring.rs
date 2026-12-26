//! The projects of the last run open again as they were left (REL-3).

use rune::QuitReason;

use super::*;
use crate::{projects::session::file, shell::places::Room};
use webcyclone_core::api::tool_windows::Dock;

/// Where the text of a tab is scrolled, as the set keeps it.
fn scroll_of(rt: &Runtime<State>, tab: u64) -> [f32; 2] {
    rt.state.editor.tab(tab).expect("the tab").scroll.get()
}

/// REL-3, UI-8: after quitting, a start without a directory opens the same projects in the same order, the one that was
/// in front in front and put together; the other waits for the person, who sees its name; shown, it is put together with
/// its tabs. In each the tabs are the same, with the carets where they were, and the same one is current.
#[test]
fn rs3_rel3_ui8_two_projects_open_again_as_they_were_left() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("one.ts", "let one = 1;\nlet two = 2;\nlet three = 3;\n")
        .file("two.ts", &"let line;\n".repeat(200));
    let b = Directory::new("b").file("b.ts", "let b = 1;\nlet bb = 2;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("one.ts");
    put_caret(&mut desk.front().rt, 2, 4);
    desk.open_file("two.ts");
    put_caret(&mut desk.front().rt, 40, 3);
    let front = desk.front().rt.state.editor.front().unwrap().id;
    let scroll = editor::scroll_key(front);
    desk.front()
        .rt
        .update(move |_, tx| tx.scroll_to_instant(scroll, 0., 300.));
    desk.open(b.root());
    desk.open_file("b.ts");
    put_caret(&mut desk.front().rt, 1, 1);
    let left = tabs(&desk.project(a.root()).rt);
    desk.wait("the scroll is known", |desk| {
        let window = desk.project(a.root());
        scroll_of(&window.rt, front) == [0., 300.]
    });
    desk.quit();
    // The file is the one of the release on GPUI, where the scroll of a text is 0 or less.
    let written = std::fs::read_to_string(person.set()).unwrap();
    assert!(written.contains("scroll-y = -300.0"), "{written}");

    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.roots(), [a.root(), b.root()], "in the same order");
    assert_eq!(desk.built(), [false, true], "the other one waits");
    assert_eq!(desk.front_title(), "b");
    desk.wait("the tab of the one in front", |desk| {
        tabs(&desk.front().rt).0 == [("b.ts".into(), Position::new(1, 1))]
    });
    let said = waiting(desk.project(a.root())).expect("the line of the project that waits");
    assert!(
        said.contains("The project opens when this window is in front"),
        "{said}"
    );

    let key = desk.key_of(a.root());
    desk.program.go_to(&key);
    desk.wait("the project is put together", |desk| {
        desk.built() == [true, true]
    });
    assert_eq!(waiting(desk.window(&key)), None, "the project instead");
    desk.wait("its tabs", |desk| tabs(&desk.window(&key).rt).0.len() == 2);
    assert_eq!(tabs(&desk.window(&key).rt), left);
    let front = desk.window(&key).rt.state.editor.front().unwrap().id;
    desk.wait("the scroll is as it was", |desk| {
        desk.window(&key)
            .rt
            .scroll_offset_f64(&editor::scroll_key(front))
            == Some((0., 300.))
    });
    assert_eq!(messages(&desk.window(&key).rt), Vec::<String>::new());
    // The person comes back to a project they looked at: the recent ones are as they were.
    assert_eq!(person.recent(), [b.root(), a.root()]);
}

/// E26, REL-3: the splits come back with the tabs of each, a document that was in two of them in both, each tab with its
/// caret, and the person works where they did.
#[test]
fn e26_rel3_the_splits_come_back() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("one.ts", "let one = 1;\nlet two = 2;\nlet three = 3;\n")
        .file("two.ts", &"let line;\n".repeat(200))
        .file("three.ts", "let three;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("three.ts");
    desk.open_file("one.ts");
    put_caret(&mut desk.front().rt, 2, 4);
    // The window does a command after the core: what comes next waits for the splits.
    let run = |desk: &mut Desk, command: &str, after: &str| {
        let project = desk.front().rt.state.project.clone().unwrap();
        project
            .host
            .commands
            .execute(command.into(), Vec::new())
            .unwrap();
        desk.wait(after, |desk| {
            desk.front().rt.state.editor.groups_shown() == after
        });
        crate::testing::settle(&mut desk.front().rt, 3);
    };
    run(
        &mut desk,
        editor::splits::commands::SPLIT_RIGHT,
        "[three.ts one.ts*] | [one.ts*!]",
    );
    put_caret(&mut desk.front().rt, 1, 1);
    desk.open_file("two.ts");
    desk.open_file("one.ts");
    run(
        &mut desk,
        editor::splits::commands::SPLIT_DOWN,
        "[three.ts one.ts*] | ([one.ts* two.ts] / [one.ts*!])",
    );
    put_caret(&mut desk.front().rt, 0, 3);
    let shape = "[three.ts one.ts*] | ([one.ts*! two.ts] / [one.ts*])";
    run(&mut desk, crate::plugin::PREVIOUS_SPLIT, shape);
    // The caret of each tab in front, in the order of the groups.
    let carets = |rt: &Runtime<State>| -> Vec<Position> {
        let editor = &rt.state.editor;
        let groups = editor::splits::kept::kept(editor, &|tab| Some(editor::caret_of(tab)));
        let mut carets = Vec::new();
        groups
            .expect("splits")
            .each(&mut |caret| carets.push(*caret));
        carets
    };
    assert_eq!(desk.front().rt.state.editor.groups_shown(), shape);
    let at = |line, character| Position::new(line, character);
    let left = [at(0, 0), at(2, 4), at(1, 1), at(0, 0), at(0, 3)];
    assert_eq!(carets(&desk.front().rt), left);
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the splits", |desk| {
        desk.front().rt.state.editor.groups_shown() == shape
    });
    let window = &mut desk.front().rt;
    crate::testing::settle(window, 3);
    assert_eq!(window.state.editor.groups_shown(), shape);
    assert_eq!(carets(window), left);
    assert_eq!(window.state.editor.tabs.len(), 3, "one document for a file");
    let front = window.state.editor.front().unwrap();
    assert_eq!(
        (front.name.as_str(), editor::caret_of(front)),
        ("one.ts", at(1, 1))
    );
    assert_eq!(messages(window), Vec::<String>::new());
}

/// REL-3: the person goes to another application while the tab of the last run is on its way to its scroll: the set gets
/// the scroll it had, not the top of the text.
#[test]
fn rs3_rel3_the_scroll_is_kept_until_the_text_is_there() {
    let person = Person::new();
    let a = Directory::new("a").file("two.ts", &"let line;\n".repeat(200));
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("two.ts");
    let front = desk.front().rt.state.editor.front().unwrap().id;
    let scroll = editor::scroll_key(front);
    let window = &mut desk.front().rt;
    window.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 300.));
    desk.wait("the scroll is known", |desk| {
        scroll_of(&desk.front().rt, front) == [0., 300.]
    });
    desk.quit();

    let mut desk = Desk::start(&person, None);
    let key = desk.key_of(a.root());
    desk.wait("the scroll is as it was", |desk| {
        // Each frame looks how the project is, so the ones that bring the text and scroll it do too.
        let window = &mut desk.window(&key).rt;
        window.update(|s, _| s.projects.look_at = Some(0.));
        let Some(front) = window.state.editor.front().map(|tab| tab.id) else {
            return false;
        };
        assert_eq!(scroll_of(window, front), [0., 300.]);
        window.scroll_offset_f64(&editor::scroll_key(front)) == Some((0., 300.))
    });
}

/// REL-3: three projects with the one in front in the middle: the others wait without any part of a project until they
/// are looked at; the system gives each window of the start the focus, and that is not the person looking at it.
#[test]
fn rs3_rel3_only_the_project_in_front_is_put_together() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    let [a, b, c] = [&roots[0], &roots[1], &roots[2]];
    person.write_set(&[a, b, c], b);
    let mut desk = Desk::start(&person, None);
    desk.settle(30);
    assert_eq!(desk.built(), [false, true, false]);
    // The window in front opened last: the others had the focus before it.
    let keys: Vec<String> = desk
        .windows
        .iter()
        .map(|window| window.key.clone())
        .collect();
    assert_eq!(keys.last(), Some(&desk.key_of(b)));
    // The command goes through the ones that wait, in the order of the set, and puts together the one it comes to.
    desk.run(NEXT_PROJECT);
    desk.wait("the third project", |desk| {
        desk.built() == [false, true, true]
    });
    assert_eq!(desk.front_title(), "c");
    desk.wait("its tab", |desk| {
        tabs(&desk.front().rt).0 == [("f.ts".into(), Position::new(2, 0))]
    });
    desk.run(NEXT_PROJECT);
    desk.wait("round", |desk| desk.built() == [true, true, true]);
    assert_eq!(desk.front_title(), "a");
}

/// REL-3: the system gives a window of the start the focus by itself, before the one the person left has it: the project
/// waits on, and the focus counts when the start is over.
#[test]
fn rs3_rel3_the_focus_of_the_start_is_not_the_person_looking() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let making = desk::Making {
        is_behind: true,
        ..desk::Making::default()
    };
    let mut desk = Desk::start_as(&person, None, making);
    assert_eq!(desk.built(), [false, true], "also behind other programs");
    let first = desk.key_of(&roots[0]);
    desk.focus(&first);
    desk.settle(20);
    assert_eq!(desk.built(), [false, true]);
    // Two seconds later it still has the focus, and the window wakes by itself.
    let next = desk.window(&first).rt.next_wake();
    assert!(next.is_some_and(|next| next <= STARTS), "{next:?}");
    desk.wait("the person looks at it", |desk| {
        desk.built() == [true, true]
    });
}

/// REL-3: a window of the start that never got the focus — the program started behind other ones, or the window is a tab
/// behind another one — waits on after the start, and the project in front stays the one the person left there.
#[test]
fn rs3_rel3_a_window_without_the_focus_waits_after_the_start_too() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let making = desk::Making {
        is_behind: true,
        ..desk::Making::default()
    };
    let mut desk = Desk::start_as(&person, None, making);
    let begun = std::time::Instant::now();
    desk.wait("the start is over", |_| {
        begun.elapsed() > STARTS + STARTS / 4
    });
    assert_eq!(desk.built(), [false, true]);
    desk.quit();
    let set = std::fs::read_to_string(person.set()).unwrap();
    let front = set.lines().find(|line| line.starts_with("active"));
    assert!(
        front.is_some_and(|line| line.contains(roots[1].to_str().unwrap())),
        "{front:?}"
    );
}

/// REL-3, UI-8: a named directory opens in front of the set, put together; one of the set is not opened twice.
#[test]
fn rs3_rel3_a_named_directory_opens_in_front_of_the_set() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let mut desk = Desk::start(&person, Some(&roots[2]));
    assert_eq!(desk.roots(), roots);
    assert_eq!(desk.built(), [false, false, true]);
    assert_eq!(desk.front_title(), "c");
    desk.quit();
    let mut desk = Desk::start(&person, Some(&roots[0]));
    assert_eq!(desk.roots(), roots);
    assert_eq!(desk.built(), [true, false, false]);
    assert_eq!(desk.front_title(), "a");
    // The person opened it; the ones the start opened again did not become recent.
    desk.wait("the recent ones", |_| person.recent().len() == 2);
    assert_eq!(person.recent(), [&*roots[0], &*roots[2]]);
}

/// REL-3: a closed project is not opened again, and it is as it was left when the person opens it later.
#[test]
fn rs3_rel3_a_closed_project_is_not_opened_again_and_keeps_how_it_was_left() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open_file("f.ts");
    put_caret(&mut desk.front().rt, 2, 1);
    desk.run(CLOSE_PROJECT);
    desk.quit();
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a"]);
    desk.open(b.root());
    desk.wait("its tab", |desk| {
        tabs(&desk.front().rt).0 == [("f.ts".into(), Position::new(2, 1))]
    });
}

/// REL-3, UI-2: the places of the tool windows are as they were left: their sizes, and a window the person closed stays
/// closed though it opens at the start.
#[test]
fn rs3_rel3_ui2_the_places_are_as_they_were_left() {
    use crate::testing::{SAMPLE_WINDOW, register_sample, sample_views};
    let making = || desk::Making {
        plugins: register_sample,
        with_views: sample_views,
        ..desk::Making::default()
    };
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    let mut desk = Desk::start_as(&person, Some(a.root()), making());
    desk.settle(5);
    let shows = |desk: &mut Desk| {
        let places = &desk.front().rt.state.shell.places;
        places.is_shown(SAMPLE_WINDOW)
    };
    assert!(shows(&mut desk), "it opens at the start");
    desk.front().rt.update(|s, _| {
        let room = Room {
            width: 1280.,
            height: 800.,
        };
        assert!(s.shell.places.drag_to(Dock::Left, 333., room));
    });
    desk.quit();
    let mut desk = Desk::start_as(&person, None, making());
    desk.settle(5);
    assert!(shows(&mut desk));
    let places = &desk.front().rt.state.shell.places;
    assert_eq!(places.size(Dock::Left), 333.);
    desk.front().rt.update(|s, _| {
        s.shell.places.hide_place(Dock::Left);
    });
    desk.settle(2);
    assert!(!shows(&mut desk), "the person closes it");
    desk.quit();
    let mut desk = Desk::start_as(&person, None, making());
    desk.settle(20);
    assert!(!shows(&mut desk), "and it stays closed");
}

/// REL-3: the program ended without a word: what was written last opens again, and it was written soon after the change.
#[test]
fn rs3_rel3_after_a_crash_the_last_written_is_opened() {
    let person = Person::new();
    let [a, b, _] = three();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open(b.root());
    desk.open_file("f.ts");
    desk.wait("the set is written by itself", |_| {
        let text = std::fs::read_to_string(person.set()).unwrap_or_default();
        text.contains("f.ts") && text.contains("version = 1")
    });
    desk.crashes();
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a", "b"]);
    desk.wait("its tab", |desk| tabs(&desk.front().rt).0.len() == 1);
}

/// REL-3 (docs/decisions/0120): the tabs of the last run open when the settings of the person are read, however long that
/// takes: a plugin that hears of a document before gets the defaults, and offers what the person switched off.
#[test]
fn rs3_rel3_the_tabs_open_after_the_settings_are_read() {
    let person = Person::new();
    let project = Directory::new("a").file("f.ts", "let a;\n");
    let mut desk = Desk::start(&person, Some(project.root()));
    let key = desk.key_of(project.root());
    let mut left = desk.program.project(&key).unwrap().1;
    left.tabs.tabs = vec![file::TabPlace {
        path: "f.ts".into(),
        caret: Position::new(0, 0),
        scroll: (0., 0.),
        is_pinned: false,
    }];
    // The settings are read when the test says so.
    let (reading, read) = async_channel::bounded(1);
    desk.front().rt.update(move |s, _| {
        s.project.as_mut().unwrap().configuration_read = read;
        here::put_back(s, left);
    });
    for _ in 0..100 {
        desk.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(desk.front().rt.state.editor.tabs.is_empty());
    drop(reading);
    desk.wait("its tab", |desk| {
        !desk.front().rt.state.editor.tabs.is_empty()
    });
}

/// U57, UI-171: a tab whose file is in an encoding of one byte comes back: the settings that name it are read before it.
#[test]
fn u57_rel3_a_tab_in_another_encoding_comes_back() {
    let person = Person::new();
    let settings = "[editor]\nfile-encodings = [\"*.txt: windows-1251\"]\n";
    let a = Directory::new("a").file(".webcyclone/settings.toml", settings);
    std::fs::write(a.root().join("old.txt"), b"\xcc\xe8\xf0\n").unwrap();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("old.txt");
    desk.quit();
    let mut desk = Desk::start(&person, None);
    desk.wait("the tab", |desk| {
        let front = desk.front().rt.state.editor.front();
        front.is_some_and(|tab| tab.edit.text == "Мир\n")
    });
    assert_eq!(messages(&desk.front().rt), Vec::<String>::new());
    desk.quit();
}

/// REL-3: the carets alone are written when the program goes behind other ones, not at every step of the person.
#[test]
fn rs3_rel3_the_carets_are_written_when_the_program_goes_behind() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\nlet b;\nlet c;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.open_file("f.ts");
    let written = || std::fs::read_to_string(person.set()).unwrap_or_default();
    desk.wait("the tab is written", |_| written().contains("f.ts"));
    put_caret(&mut desk.front().rt, 2, 3);
    desk.settle(30);
    assert!(!written().contains("line = 2"), "{}", written());
    desk.go_behind();
    desk.wait("the caret is written", |_| written().contains("line = 2"));
}

/// REL-3: quitting while a project waits, or while the tabs of one are being read, keeps how it was left.
#[test]
fn rs3_rel3_quitting_before_a_project_is_there_keeps_how_it_was_left() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let mut desk = Desk::start(&person, None);
    desk.wait("the tab", |desk| tabs(&desk.front().rt).0.len() == 1);
    // As if the disk did not answer yet: the tabs are not there.
    desk.front().rt.update(|s, _| {
        s.projects.never_restored();
        let tab = s.editor.front().unwrap().id;
        editor::close(&mut s.editor, tab);
    });
    desk.settle(20);
    assert!(desk.front().rt.state.projects.is_restoring());
    assert!(desk.ask_to_quit(QuitReason::User));
    desk.ends();
    let text = std::fs::read_to_string(person.set()).unwrap();
    let file::Read::Saved(saved) = file::parse(&text) else {
        panic!("{text}");
    };
    let lines: Vec<(PathBuf, u32)> = saved
        .projects
        .iter()
        .map(|project| (project.root.clone(), project.tabs.tabs[0].caret.line))
        .collect();
    assert_eq!(lines, [(roots[0].clone(), 0), (roots[1].clone(), 1)]);
    assert_eq!(saved.active.as_ref(), Some(&roots[1]));
}

/// REL-3: a project whose directory is gone is left out and told; its tabs whose files are gone are not opened. Without
/// any project the window without one says it.
#[test]
fn rs3_rel3_what_is_gone_is_left_out_and_told() {
    let person = Person::new();
    let a = Directory::new("a").file("other.ts", "let a;\n");
    let gone = a.root().join("gone");
    person.write_set(&[a.root(), &gone], &gone);
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a"]);
    desk.wait("the one that is gone is told", |desk| {
        messages(&desk.front().rt).len() == 1
    });
    let said = messages(&desk.front().rt).join("\n");
    assert!(
        said.contains("gone") && said.contains("not there any more"),
        "{said}"
    );
    desk.wait("the tabs are read", |desk| {
        !desk.front().rt.state.projects.is_restoring()
    });
    assert_eq!(tabs(&desk.front().rt).0, []);
    let person = Person::new();
    person.write_set(&[&gone], &gone);
    let mut desk = Desk::start(&person, None);
    assert!(desk.has_welcome());
    desk.wait("the window without a project tells", |desk| {
        messages(&desk.front().rt).len() == 1
    });
}

/// REL-3: the directory of a project that waits is away when the person looks at it: the window says why, Try Again puts
/// it together once it is back, and how it was left is kept meanwhile.
#[test]
fn rs3_rel3_a_project_whose_directory_is_away_waits_for_it() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let mut desk = Desk::start(&person, None);
    let away = roots[0].with_extension("away");
    std::fs::rename(&roots[0], &away).unwrap();
    let key = desk.key_of(&roots[0]);
    desk.program.go_to(&key);
    desk.wait("it says why", |desk| {
        waiting(desk.window(&key)).is_some_and(|said| said.contains("cannot be reached"))
    });
    // The commands of the projects work there.
    desk.run(PREVIOUS_PROJECT);
    assert_eq!(desk.front_title(), "b");
    // Each look at the window and each press asks the disk again: the button is there once it answered.
    let still_away = |desk: &mut Desk| {
        desk.wait("still away", |desk| {
            desk.window(&key).rt.find(WAITING_RETRY_ID).is_some()
        });
    };
    desk.program.go_to(&key);
    desk.settle(3);
    still_away(&mut desk);
    click(&mut desk.front().rt, WAITING_RETRY_ID);
    still_away(&mut desk);
    std::fs::rename(&away, &roots[0]).unwrap();
    click(&mut desk.front().rt, WAITING_RETRY_ID);
    desk.wait("it is put together", |desk| desk.built() == [true, true]);
    desk.wait("with its tab", |desk| tabs(&desk.front().rt).0.len() == 1);
}

/// REL-3, UI-8: a project that waits closes without a question, by the command and by the button of its window; the last
/// one leaves the window without a project, and the next start has none.
#[test]
fn rs3_rel3_ui8_the_projects_that_wait_close() {
    let person = Person::new();
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1], &roots[2]], &roots[1]);
    let mut desk = Desk::start(&person, None);
    let waits = desk.key_of(&roots[0]);
    desk.window(&waits).rt.update(|s, tx| {
        crate::window::run_command(s, CLOSE_PROJECT, Vec::new(), tx).unwrap();
    });
    desk.settle(3);
    assert_eq!(desk.titles(), ["b", "c"]);
    desk.run(CLOSE_PROJECT);
    assert_eq!(desk.titles(), ["c"]);
    assert!(!desk.has_welcome(), "the one that waits is a project");
    let last = desk.key_of(&roots[2]);
    desk.close_by_the_button(&last);
    assert!(desk.has_welcome());
    desk.quit();
    let desk = Desk::start(&person, None);
    assert!(desk.has_welcome());
    assert_eq!(desk.titles(), Vec::<String>::new());
}

/// REL-3: with `projects.reopen` off the start opens nothing by itself, and a project the person opens is still as it was
/// left.
#[test]
fn rs3_rel3_with_the_setting_off_only_what_the_person_opens_is_as_it_was_left() {
    let person = Person::new().settings("[app]\nreopen-projects = false\n");
    let projects = three();
    let roots = roots(&projects);
    person.write_set(&[&roots[0], &roots[1]], &roots[1]);
    let mut desk = Desk::start(&person, None);
    assert!(desk.has_welcome());
    assert_eq!(desk.titles(), Vec::<String>::new());
    desk.open(&roots[1]);
    desk.wait("its tab", |desk| {
        tabs(&desk.front().rt).0 == [("f.ts".into(), Position::new(1, 0))]
    });
}

/// REL-3: a file of the set that cannot be read is told and written anew; the one of a newer version is neither read nor
/// written over.
#[test]
fn rs3_rel3_a_file_of_the_set_that_cannot_be_used_is_told() {
    let person = Person::new();
    let a = Directory::new("a").file("f.ts", "let a;\n");
    std::fs::create_dir_all(person.paths().data_dir()).unwrap();
    std::fs::write(person.set(), "version = 1\nopen = [").unwrap();
    let mut desk = Desk::start(&person, None);
    assert!(desk.has_welcome());
    desk.wait("it is told", |desk| messages(&desk.front().rt).len() == 1);
    desk.open(a.root());
    desk.quit();
    let text = std::fs::read_to_string(person.set()).unwrap();
    assert!(
        text.contains("version = 1") && text.contains("/a\""),
        "{text}"
    );

    let newer = "version = 99\nwhat = \"nobody knows\"\n";
    std::fs::write(person.set(), newer).unwrap();
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.wait("it is told", |desk| {
        messages(&desk.front().rt).join("").contains("version 99")
    });
    desk.quit();
    assert_eq!(std::fs::read_to_string(person.set()).unwrap(), newer);
}

/// UI-8, REL-3: a second WebCyclone opens only what it is given and leaves the set of the first one alone; it says so.
#[test]
fn rs3_ui8_rel3_a_second_program_neither_opens_nor_writes_the_set_of_the_first() {
    let person = Person::new();
    let [a, b, c] = three();
    let mut first = Desk::start(&person, Some(a.root()));
    first.open(b.root());
    first.wait("the set is written", |_| person.set().exists());
    let mut second = Desk::start(&person, Some(c.root()));
    assert_eq!(second.titles(), ["c"]);
    second.wait("it says so", |desk| {
        messages(&desk.front().rt)
            .join("")
            .contains("another WebCyclone")
    });
    second.quit();
    first.quit();
    let desk = Desk::start(&person, None);
    assert_eq!(desk.titles(), ["a", "b"]);
}

/// REL-3, REL-1: a set that cannot be written is said once and written again by itself when it can be.
#[cfg(unix)]
#[test]
fn rs3_rel3_rel1_a_refused_set_is_said_once_and_written_when_it_can_be() {
    use std::os::unix::fs::PermissionsExt as _;
    let person = Person::new();
    let [a, b, _] = three();
    std::fs::create_dir_all(person.paths().data_dir()).unwrap();
    let permit = |mode: u32| {
        let permissions = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(person.paths().data_dir(), permissions).unwrap();
    };
    let mut desk = Desk::start(&person, Some(a.root()));
    desk.wait("the set is written", |_| person.set().exists());
    desk.wait("the recent ones too", |_| !person.recent().is_empty());
    permit(0o555);
    desk.open(b.root());
    let said = |desk: &mut Desk| {
        let mut said = Vec::new();
        for window in &desk.windows {
            said.extend(messages(&window.rt));
        }
        // The set or the recent projects, whichever was refused first: they are in one directory.
        said.retain(|text| text.contains("cannot be remembered"));
        said.len()
    };
    desk.wait("it is said", |desk| said(desk) == 1);
    // The next tries say nothing.
    let until = Instant::now() + Duration::from_secs(3);
    desk.wait("a while", |_| Instant::now() > until);
    assert_eq!(said(&mut desk), 1);
    permit(0o755);
    desk.wait("it is written", |_| {
        let text = std::fs::read_to_string(person.set()).unwrap_or_default();
        text.contains("/b\"")
    });
}

/// ED-08, REL-3: the pinned tabs are pinned after a start too; with splits, in the split where they were.
#[test]
fn e24_rel3_the_pinned_tabs_come_back() {
    let person = Person::new();
    let a = Directory::new("a")
        .file("one.ts", "let one;\n")
        .file("two.ts", "let two;\n")
        .file("three.ts", "let three;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    for name in ["one.ts", "two.ts", "three.ts"] {
        desk.open_file(name);
    }
    // The tabs of every split, one after another, `^` is a pinned one.
    let pins = |rt: &Runtime<State>| -> Vec<String> {
        let editor = &rt.state.editor;
        let name = |tab: &editor::tab::Tab| {
            let pin = if editor.is_pinned(tab.id) { "^" } else { "" };
            format!("{}{pin}", tab.name)
        };
        let mut names = Vec::new();
        match editor::splits::kept::kept(editor, &|tab| Some(name(tab))) {
            Some(mut splits) => splits.each(&mut |tab| names.push(tab.clone())),
            None => {
                let tabs = editor::splits::kept::documents(editor).into_iter();
                names.extend(tabs.map(name));
            }
        }
        names
    };
    desk.front().rt.update(|s, _| {
        for name in ["three.ts", "two.ts"] {
            let id = s.editor.named(name).expect("a tab").id;
            s.editor.pin(id);
        }
    });
    let left = ["three.ts^", "two.ts^", "one.ts"];
    assert_eq!(pins(&desk.front().rt), left);
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the pins", |desk| pins(&desk.front().rt) == left);
    // The same file in two splits, pinned in the second one only.
    desk.front().rt.update(|s, _| {
        for name in ["three.ts", "two.ts"] {
            let id = s.editor.named(name).expect("a tab").id;
            editor::tabs::pins::turn(&mut s.editor, id);
        }
    });
    let project = desk.front().rt.state.project.clone().unwrap();
    let split = editor::splits::commands::SPLIT_RIGHT.to_owned();
    project.host.commands.execute(split, Vec::new()).unwrap();
    desk.wait("two splits", |desk| pins(&desk.front().rt).len() == 4);
    desk.front().rt.update(|s, _| {
        let front = s.editor.front().expect("a tab in front").id;
        s.editor.pin(front);
    });
    let left = pins(&desk.front().rt);
    let of_the_first = left[..3].join(" ");
    assert!(
        !of_the_first.contains('^') && left[3] == "three.ts^",
        "{left:?}"
    );
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the pins of the splits", |desk| {
        pins(&desk.front().rt) == left
    });
}

/// E52, REL-3: Override File Type holds after a start, for a tab that comes back and for a file that opens later; a file
/// whose name says its type again has it from the name.
#[test]
fn e52_rel3_the_type_the_person_chose_comes_back() {
    use crate::editor::{kinds::lists, menu::view::item_key};
    let person = Person::new();
    let a = Directory::new("a")
        .file("one.foo", "let one;\n")
        .file("two.foo", "let two;\n")
        .file("three.foo", "let three;\n");
    let mut desk = Desk::start(&person, Some(a.root()));
    let choose = |desk: &mut Desk, file: &str, row: &str, language: &str| {
        desk.open_file(file);
        let project = desk.front().rt.state.project.clone().unwrap();
        let command = lists::OVERRIDE_FILE_TYPE.to_owned();
        project.host.commands.execute(command, Vec::new()).unwrap();
        desk.wait("the list", |desk| {
            desk.front().rt.state.editor.parts.menu.open.is_some()
        });
        crate::testing::settle(&mut desk.front().rt, 3);
        click(&mut desk.front().rt, &item_key(row));
        desk.wait("the type", |desk| language_of(&desk.front().rt) == language);
    };
    let css = lists::type_row("css");
    choose(&mut desk, "three.foo", &css, "css");
    choose(&mut desk, "three.foo", "by-the-name", "plaintext");
    choose(&mut desk, "two.foo", &css, "css");
    desk.front().rt.update(|s, _| {
        for name in ["two.foo", "three.foo"] {
            let id = s.editor.named(name).expect("a tab").id;
            editor::ask_to_close(&mut s.editor, id);
        }
    });
    choose(
        &mut desk,
        "one.foo",
        &lists::type_row("typescript"),
        "typescript",
    );
    desk.quit();

    let mut desk = Desk::start(&person, None);
    desk.wait("the tab", |desk| {
        desk.front().rt.state.editor.front().is_some()
    });
    assert_eq!(tabs(&desk.front().rt).0.len(), 1, "the others are closed");
    assert_eq!(language_of(&desk.front().rt), "typescript");
    desk.open_file("two.foo");
    assert_eq!(language_of(&desk.front().rt), "css");
    desk.open_file("three.foo");
    assert_eq!(language_of(&desk.front().rt), "plaintext");
}

fn language_of(rt: &Runtime<State>) -> &str {
    &rt.state.editor.front().expect("a tab in front").language
}

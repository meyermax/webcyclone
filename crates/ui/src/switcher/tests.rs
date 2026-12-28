//! UI-9, RS-3: the button of the project and its list over the windows of a program without a screen. The tests are the
//! ones of `main` (`crates/app/tests/application/project_switcher.rs`), their requirement after `rs3_`; the rules of the
//! list, of the badge and of the branch are tested beside them.

use std::sync::{Condvar, Mutex};

use super::*;
use crate::{
    projects::{
        desk::{Desk, Making, Person, Window},
        plugin::{CLOSE_PROJECT, RECENT_PROJECTS},
    },
    testing::{click, element, focused, press_keys, type_text},
};

/// A directory of projects of the test, with the projects in it by their names.
struct Work(tempfile::TempDir);

impl Work {
    fn new() -> Self {
        let made = tempfile::Builder::new().prefix("work-").tempdir();
        Self(made.unwrap())
    }

    /// A project at this path under the directory, with one file.
    fn project(&self, path: &str) -> PathBuf {
        let root = self.0.path().canonicalize().unwrap().join(path);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.ts"), "let a;\n").unwrap();
        root
    }

    /// A label of the list with the directory of the test as `…`.
    fn short(&self, label: String) -> String {
        let here = self.0.path().canonicalize().unwrap();
        label.replace(here.to_str().unwrap(), "…")
    }

    fn list(&self, desk: &mut Desk) -> Vec<String> {
        let labels = desk.front().rt.state.switcher.labels().into_iter();
        labels.map(|label| self.short(label)).collect()
    }

    fn chosen(&self, desk: &mut Desk) -> Option<String> {
        let chosen = desk.front().rt.state.switcher.highlighted()?;
        Some(self.short(chosen))
    }

    /// Waits until the list is this: the disk answers on threads.
    fn wait(&self, desk: &mut Desk, expected: &[&str]) {
        desk.wait(&format!("the list is {expected:?}"), |desk| {
            self.list(desk) == expected
        });
    }
}

fn is_open(desk: &mut Desk) -> bool {
    desk.front().rt.state.switcher.is_open()
}

fn keys(desk: &mut Desk, keys: &str) {
    press_keys(&mut desk.front().rt, keys);
    desk.settle(2);
}

fn write(desk: &mut Desk, text: &str) {
    type_text(&mut desk.front().rt, text);
    desk.settle(1);
}

/// Opens the list with a query; the list is closed.
fn find(desk: &mut Desk, query: &str) {
    desk.run(RECENT_PROJECTS);
    write(desk, query);
}

fn head(root: &Path, text: &str) {
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/HEAD"), text).unwrap();
}

/// UI-9: the button has the badge and the name of the project, the name a namesake has in its tab, and the whole path
/// where the pointer rests.
#[test]
fn rs3_ui9_the_button_has_the_name_of_the_project_and_of_its_namesakes() {
    let (work, person) = (Work::new(), Person::new());
    let (one, two) = (work.project("work/app"), work.project("home/app"));
    let label = |window: &Window| element(&window.rt, BUTTON_ID).label.unwrap_or_default();
    let mut desk = Desk::start(&person, Some(&one));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    let said = |name: &str| format!("Project {name}: open projects and recent ones");
    assert_eq!(label(desk.project(&one)), said("app"));
    desk.open(&two);
    assert_eq!(label(desk.project(&one)), said("app — work"));
    assert_eq!(label(desk.project(&two)), said("app — home"));
    let tree = crate::testing::element_text(&desk.project(&two).rt, BUTTON_ID).unwrap();
    let path = crate::shell::title_bar::home_relative(&two);
    assert!(tree.contains(&path), "{tree}");
}

/// UI-9: a click on the button opens the list with the focus in it, a second click closes it, Escape too, also with a
/// query, and a click outside of it; the focus goes back where it was.
#[test]
fn rs3_ui9_a_click_on_the_button_opens_the_list_and_escape_closes_it() {
    let (work, person) = (Work::new(), Person::new());
    let alpha = work.project("alpha");
    let mut desk = Desk::start(&person, Some(&alpha));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    desk.open_file("a.ts");
    let before = focused(&mut desk.front().rt);
    assert!(before.is_some());
    let press_button = |desk: &mut Desk| {
        click(&mut desk.front().rt, BUTTON_ID);
        desk.settle(30);
    };
    press_button(&mut desk);
    let list = ["Open…", "# Open Projects", "alpha — …/alpha (this window)"];
    assert_eq!(work.list(&mut desk), list);
    assert_eq!(focused(&mut desk.front().rt).as_deref(), Some(QUERY_ID));
    // The list is under the button.
    let button = crate::testing::rect(&desk.front().rt, BUTTON_ID);
    let shown = crate::testing::rect(&desk.front().rt, LIST_ID);
    assert!(shown[1] >= button[1] + button[3], "{shown:?} {button:?}");
    write(&mut desk, "zzz");
    assert_eq!(work.list(&mut desk), [""; 0]);
    let note = desk.front().rt.find(NOTE_ID).is_some();
    assert!(note, "the list says that nothing matches");

    press_button(&mut desk);
    assert!(!is_open(&mut desk), "a second click closes it");
    assert_eq!(focused(&mut desk.front().rt), before, "the focus is back");
    find(&mut desk, "al");
    keys(&mut desk, "escape");
    assert!(!is_open(&mut desk), "Escape closes it at once");
    desk.settle(30);
    assert_eq!(focused(&mut desk.front().rt), before);

    // A press anywhere else in the window closes it too.
    press_button(&mut desk);
    assert!(is_open(&mut desk));
    let list = crate::testing::rect(&desk.front().rt, LIST_ID);
    let (x, y) = (list[0] + list[2] + 60., list[1] + list[3] + 60.);
    let rt = &mut desk.front().rt;
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    desk.settle(30);
    assert!(!is_open(&mut desk), "a click outside closes it");
    assert_eq!(focused(&mut desk.front().rt), before, "the focus is back");
    write(&mut desk, "x");
    let text = desk.front().rt.state.editor.tabs[0].edit.text.clone();
    assert_eq!(text, "xlet a;\n", "the editor has the keys again");
}

/// UI-9: the open projects in the order of the windows, the one of the window marked; a closed one is among the recent
/// ones; the list highlights the first other open one; Enter goes to an open one and opens a recent one.
#[test]
fn rs3_ui9_the_list_goes_to_an_open_project_and_opens_a_recent_one() {
    let (work, person) = (Work::new(), Person::new());
    let [a, b, c] = ["alpha", "beta", "gamma"].map(|name| work.project(name));
    let mut desk = Desk::start(&person, Some(&a));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    desk.run(RECENT_PROJECTS);
    assert_eq!(work.chosen(&mut desk).as_deref(), Some("Open…"));
    keys(&mut desk, "escape");
    desk.open(&b);
    desk.open(&c);
    desk.run(RECENT_PROJECTS);
    let open = [
        "Open…",
        "# Open Projects",
        "alpha — …/alpha",
        "beta — …/beta",
        "gamma — …/gamma (this window)",
    ];
    assert_eq!(work.list(&mut desk), open);
    keys(&mut desk, "escape");

    let key = desk.key_of(&b);
    desk.focus(&key);
    desk.run(CLOSE_PROJECT);
    desk.wait("beta is closed", |desk| desk.roots().len() == 2);
    let key = desk.key_of(&c);
    desk.focus(&key);
    desk.wait("beta is a recent one", |desk| {
        let (recent, _) = desk.program.recent();
        recent.contains(&b)
    });
    desk.run(RECENT_PROJECTS);
    let closed = [
        "Open…",
        "# Open Projects",
        "alpha — …/alpha",
        "gamma — …/gamma (this window)",
        "# Recent Projects",
        "beta — …/beta",
    ];
    assert_eq!(work.list(&mut desk), closed);
    assert_eq!(work.chosen(&mut desk).as_deref(), Some("alpha — …/alpha"));
    // Past the project of the window to the recent one.
    keys(&mut desk, "down");
    keys(&mut desk, "down");
    assert_eq!(work.chosen(&mut desk).as_deref(), Some("beta — …/beta"));
    keys(&mut desk, "enter");
    desk.wait("beta opens again", |desk| {
        desk.roots().iter().eq([&a, &c, &b])
    });
    desk.wait("beta is in front", |desk| desk.front_title() == "beta");

    desk.run(RECENT_PROJECTS);
    keys(&mut desk, "enter");
    assert!(!is_open(&mut desk));
    assert_eq!(desk.front_title(), "alpha", "alpha in front");
    // By a click as well.
    desk.run(RECENT_PROJECTS);
    desk.settle(30);
    click(&mut desk.front().rt, &line_key(2));
    desk.settle(2);
    assert_eq!(desk.front_title(), "gamma");
}

/// UI-8: without a directory of data the recent projects are the ones of this run, the last opened first.
#[test]
fn rs3_ui8_without_a_directory_of_data_the_recent_projects_are_of_this_run() {
    let (work, person) = (Work::new(), Person::new());
    let [a, b, c] = ["alpha", "beta", "gamma"].map(|name| work.project(name));
    let making = Making {
        has_files: false,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(&a), making);
    desk.open(&b);
    desk.open(&c);
    // Time for the answer of a thread, which is none.
    std::thread::sleep(std::time::Duration::from_millis(50));
    desk.settle(3);
    assert_eq!(desk.program.recent(), (vec![c, b, a.clone()], None));
    let key = desk.key_of(&a);
    desk.focus(&key);
    desk.run(CLOSE_PROJECT);
    desk.wait("alpha is closed", |desk| desk.roots().len() == 2);
    desk.run(RECENT_PROJECTS);
    let list = work.list(&mut desk);
    assert_eq!(
        list[4..],
        ["# Recent Projects", "alpha — …/alpha"],
        "{list:?}"
    );
    assert_eq!(
        person.recent(),
        <[PathBuf; 0]>::default(),
        "nothing is written"
    );
}

/// U21, UI-01: the window without a project has the recent projects with their paths and a field with the focus: what is
/// typed looks for one, Escape shows all of them, Enter and a click open one.
#[test]
fn u21_ui1_the_window_without_a_project_has_the_recent_ones() {
    let (work, person) = (Work::new(), Person::new());
    let [a, b, c] = ["alpha", "beta", "gamma"].map(|name| work.project(name));
    let file = crate::shell::recent::RecentFile::of(Some(&person.paths()));
    for root in [&c, &b, &a] {
        file.add(root).unwrap();
    }
    let mut desk = Desk::start(&person, None);
    let all = [
        "# Recent Projects",
        "alpha — …/alpha",
        "beta — …/beta",
        "gamma — …/gamma",
    ];
    work.wait(&mut desk, &all);
    assert_eq!(focused(&mut desk.front().rt).as_deref(), Some(QUERY_ID));
    assert_eq!(work.chosen(&mut desk).as_deref(), Some("alpha — …/alpha"));
    write(&mut desk, "gam");
    // The path of the temporary directory may have the letters too: the names come first.
    assert_eq!(work.list(&mut desk)[0], "gamma — …/gamma");
    keys(&mut desk, "escape");
    assert_eq!(work.list(&mut desk), all);
    assert_eq!(focused(&mut desk.front().rt).as_deref(), Some(QUERY_ID));
    // The command has nothing to open here: the list is there.
    desk.run(RECENT_PROJECTS);
    assert_eq!(work.list(&mut desk), all);
    assert!(desk.front().rt.find("project-list-layer").is_none());
    keys(&mut desk, "down");
    keys(&mut desk, "enter");
    desk.wait("beta opens", |desk| desk.roots().iter().eq([&b]));
    assert!(!desk.has_welcome());
    desk.run(CLOSE_PROJECT);
    desk.wait("the window without a project", |desk| desk.has_welcome());
    let line = "beta — …/beta";
    desk.wait("beta is the last one", |desk| {
        work.list(desk).get(1).is_some_and(|first| first == line)
    });
    click(&mut desk.front().rt, &line_key(1));
    desk.wait("alpha opens", |desk| desk.roots().iter().eq([&a]));
}

/// U21, UI-09: a project goes out of the list by the button of its line, also one whose directory is gone, and by the key
/// Delete; the others keep their places and what the disk said of them. The directory stays as it is.
#[test]
fn u21_ui9_a_project_is_taken_out_of_the_recent_ones() {
    let (work, person) = (Work::new(), Person::new());
    let [a, b, c, d] = ["alpha", "beta", "gamma", "delta"].map(|name| work.project(name));
    head(&c, "ref: refs/heads/main\n");
    let file = crate::shell::recent::RecentFile::of(Some(&person.paths()));
    for root in [&d, &c, &b, &a] {
        file.add(root).unwrap();
    }
    std::fs::remove_dir_all(&d).unwrap();
    let mut desk = Desk::start(&person, None);
    let gamma = "gamma — …/gamma — main";
    let all = [
        "# Recent Projects",
        "alpha — …/alpha",
        "beta — …/beta",
        gamma,
        "delta — …/delta (not on the disk)",
    ];
    work.wait(&mut desk, &all);
    let has_button = |desk: &mut Desk, line| desk.front().rt.find(&remove_key(line)).is_some();
    desk.settle(2);
    assert!(has_button(&mut desk, 0), "the highlighted one");
    assert!(!has_button(&mut desk, 1));
    click(&mut desk.front().rt, &remove_key(3));
    desk.settle(2);
    assert_eq!(work.list(&mut desk), all[..4]);
    keys(&mut desk, "down");
    // With something to delete in the field the key is the field's.
    write(&mut desk, "bet");
    press_keys(&mut desk.front().rt, "left delete");
    desk.settle(2);
    assert_eq!(work.list(&mut desk)[0], all[2]);
    keys(&mut desk, "escape");
    keys(&mut desk, "down");
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(all[2]));
    keys(&mut desk, "delete");
    assert_eq!(work.list(&mut desk), [all[0], all[1], gamma]);
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(gamma));
    desk.wait("the file is written", |_| {
        person.recent() == [a.clone(), c.clone()]
    });
    assert!(b.join("a.ts").exists(), "nothing happens to its files");
    // Over a project too; an open one has no button.
    desk.open(&a);
    desk.run(RECENT_PROJECTS);
    let list = work.list(&mut desk);
    let line = list.iter().position(|line| line.starts_with("gamma"));
    // The headings are no lines.
    let line = line.expect("gamma is a recent one") - 2;
    desk.front().rt.update(move |s, _| pointed_at(s, line));
    desk.settle(2);
    assert!(!has_button(&mut desk, 1), "alpha is open");
    click(&mut desk.front().rt, &remove_key(line));
    desk.wait("the file is written", |_| person.recent() == [a.clone()]);
    assert!(is_open(&mut desk), "the list stays");
}

/// U21: the key Delete takes an open project out of nothing: it stays among the recent ones.
#[test]
fn u21_an_open_project_stays_among_the_recent_ones() {
    let (work, person) = (Work::new(), Person::new());
    let alpha = work.project("alpha");
    let mut desk = Desk::start(&person, Some(&alpha));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    desk.run(RECENT_PROJECTS);
    let is_alpha = |chosen: Option<String>| chosen.is_some_and(|row| row.starts_with("alpha"));
    for _ in 0..3 {
        if !is_alpha(work.chosen(&mut desk)) {
            keys(&mut desk, "down");
        }
    }
    assert!(is_alpha(work.chosen(&mut desk)));
    keys(&mut desk, "delete");
    let program = desk.front().rt.state.projects.program.clone().unwrap();
    assert_eq!(program.recent().0, [alpha]);
}

/// U21: a directory dropped on a window opens as a project, on the window without one too; a file opens in the window it
/// was dropped on.
#[test]
fn u21_what_is_dropped_on_a_window_opens() {
    let (work, person) = (Work::new(), Person::new());
    let [a, b, c] = ["alpha", "beta", "gamma"].map(|name| work.project(name));
    let mut desk = Desk::start(&person, None);
    desk.settle(2);
    let drop_on = |desk: &mut Desk, key: &str, path: &Path| {
        let rt = &mut desk.front().rt;
        let [x, y, w, h] = crate::testing::rect(rt, key);
        let place = Some((x + w / 2., y + h / 2.));
        rt.drop_files(vec![path.to_owned()], place);
    };
    let drop = |desk: &mut Desk, path: &Path| drop_on(desk, "title-bar", path);
    drop_on(&mut desk, LIST_ID, &a);
    desk.wait("alpha opens", |desk| desk.roots().iter().eq([&a]));
    assert!(!desk.has_welcome());
    drop(&mut desk, &b);
    desk.wait("beta opens", |desk| desk.roots().iter().eq([&a, &b]));
    desk.wait("beta is in front", |desk| desk.front_title() == "beta");
    drop(&mut desk, &b.join("a.ts"));
    desk.wait("its file opens", |desk| {
        let front = desk.front().rt.state.editor.front();
        front.is_some_and(|tab| tab.name == "a.ts")
    });
    // An editor takes the files that are dropped on it, and no directories.
    let tab = desk.front().rt.state.editor.front.unwrap();
    drop_on(&mut desk, &crate::editor::view::text_key(tab), &c);
    desk.wait("gamma opens", |desk| desk.roots().len() == 3);
    assert_eq!(desk.roots()[2], c);
}

/// UI-8: a list of recent projects that cannot be read stops nothing: the list says why it is empty, and the next project
/// writes the file anew.
#[test]
fn rs3_ui8_a_broken_list_of_recent_projects_stops_nothing() {
    let (work, person) = (Work::new(), Person::new());
    let a = work.project("alpha");
    let file = crate::shell::recent::RecentFile::of(Some(&person.paths()));
    let file = file.path().unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "projects = [1, 2\n").unwrap();
    let mut desk = Desk::start(&person, None);
    desk.wait("the file is read", |desk| desk.program.recent().1.is_some());
    desk.settle(3);
    let note = crate::testing::element_text(&desk.front().rt, NOTE_ID).unwrap_or_default();
    assert!(
        note.contains("The list of recent projects cannot be read"),
        "{note}"
    );
    keys(&mut desk, "escape");
    desk.open(&a);
    desk.wait("the file is written anew", |_| {
        person.recent() == [a.clone()]
    });
    desk.wait("nothing is wrong with it any more", |desk| {
        desk.program.recent() == (vec![a.clone()], None)
    });
}

/// UI-8, REL-1 (docs/decisions/0114): a list the system refuses to write is written when it may be; the projects of this
/// run are in the list meanwhile.
#[test]
fn rs3_ui8_rel1_a_refused_list_of_recent_projects_is_written_when_it_can_be() {
    let (work, person) = (Work::new(), Person::new());
    let [a, b] = ["alpha", "beta"].map(|name| work.project(name));
    let mut desk = Desk::start(&person, Some(&a));
    desk.wait("the first one is written", |_| {
        person.recent() == [a.clone()]
    });
    let refusal = webcyclone_core::writes::refuse(person.paths().data_dir(), 1);
    desk.open(&b);
    desk.settle(30);
    assert_eq!(desk.program.recent().0, [b.clone(), a.clone()]);
    assert_eq!(person.recent(), std::slice::from_ref(&a));
    drop(refusal);
    desk.wait("the second one is written", |_| {
        person.recent() == [b.clone(), a.clone()]
    });
}

/// UI-9: Open… is the first line and asks the system for a directory.
#[test]
fn rs3_ui9_open_asks_for_a_directory() {
    let (work, person) = (Work::new(), Person::new());
    let (alpha, beta) = (work.project("alpha"), work.project("beta"));
    let mut desk = Desk::start(&person, Some(&alpha));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    desk.run(RECENT_PROJECTS);
    keys(&mut desk, "enter");
    assert!(!is_open(&mut desk));
    desk.choose(Some(&beta));
    desk.wait("beta opens", |desk| desk.roots().iter().eq([&alpha, &beta]));
}

/// UI-9: typing finds the projects whose name matches before the ones whose path only matches, the last opened first;
/// nothing found is not chosen.
#[test]
fn rs3_ui9_typing_finds_names_before_paths() {
    let (work, person) = (Work::new(), Person::new());
    let [old, service, beside] =
        ["alpha-old", "alpha-service", "alpha-group/gamma"].map(|name| work.project(name));
    let mut desk = Desk::start(&person, Some(&old));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    desk.open(&service);
    desk.open(&beside);
    find(&mut desk, "alpha");
    let found = [
        "alpha-service — …/alpha-service (open)",
        "alpha-old — …/alpha-old (open)",
        "gamma — …/alpha-group/gamma (this window)",
    ];
    assert_eq!(work.list(&mut desk), found);
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(found[0]));
    keys(&mut desk, "escape");
    find(&mut desk, "group/gam");
    assert_eq!(work.list(&mut desk), found[2..]);
    keys(&mut desk, "escape");
    find(&mut desk, "нет такого");
    assert_eq!(work.list(&mut desk), [""; 0]);
    keys(&mut desk, "enter");
    assert!(is_open(&mut desk), "nothing to choose");
}

/// UI-9: every line has the branch of the repository of its directory; a directory that is gone is marked and not chosen.
#[test]
fn rs3_ui9_the_rows_have_the_branches_of_their_repositories() {
    let (work, person) = (Work::new(), Person::new());
    let [main, feature, detached, tree, plain] = ["main", "feature", "detached", "tree", "plain"]
        .map(|name| work.project(&format!("gone-paths/{name}")));
    let gone = work.project("gone");
    head(&main, "ref: refs/heads/main\n");
    head(&feature, "ref: refs/heads/feature/ui-9\n");
    head(&detached, "8ac4ff7d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b\n");
    let linked = main.join(".git/worktrees/tree");
    std::fs::create_dir_all(&linked).unwrap();
    std::fs::write(linked.join("HEAD"), "ref: refs/heads/other\n").unwrap();
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", linked.display())).unwrap();
    let recent = crate::shell::recent::RecentFile::of(Some(&person.paths()));
    for root in [&gone, &plain, &tree, &detached, &feature] {
        recent.add(root).unwrap();
    }
    std::fs::remove_dir_all(&gone).unwrap();
    let mut desk = Desk::start(&person, Some(&main));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    desk.wait("the recent ones are read", |desk| {
        desk.program.recent().0.len() == 6
    });
    desk.run(RECENT_PROJECTS);
    let all = [
        "Open…",
        "# Open Projects",
        "main — …/gone-paths/main — main (this window)",
        "# Recent Projects",
        "feature — …/gone-paths/feature — feature/ui-9",
        "detached — …/gone-paths/detached — 8ac4ff7",
        "tree — …/gone-paths/tree — other",
        "plain — …/gone-paths/plain",
        "gone — …/gone (not on the disk)",
    ];
    work.wait(&mut desk, &all);
    write(&mut desk, "gone");
    assert_eq!(work.list(&mut desk)[0], all[8], "the name before the paths");
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(all[4]));
    // A click on the one that is gone does nothing.
    desk.settle(30);
    click(&mut desk.front().rt, &line_key(0));
    assert!(is_open(&mut desk));
    keys(&mut desk, "enter");
    desk.wait("feature opens", |desk| {
        desk.roots().iter().eq([&main, &feature])
    });
}

/// A disk that answers for one directory when the test says so.
#[derive(Default)]
struct Slow {
    answer: Mutex<Option<Look>>,
    said: Condvar,
}

impl Slow {
    /// Gives the windows of the desk a disk that is slow for `root`.
    fn at(desk: &mut Desk, root: &Path) -> Arc<Self> {
        let slow = Arc::<Self>::default();
        let (held, root) = (slow.clone(), root.to_owned());
        desk.front().rt.state.switcher.look_at = Arc::new(move |asked| {
            if asked != root {
                return read_the_disk(asked);
            }
            let mut answer = held.answer.lock().unwrap();
            loop {
                if let Some(look) = &*answer {
                    return look.clone();
                }
                answer = held.said.wait(answer).unwrap();
            }
        });
        slow
    }

    fn says(&self, look: Look) {
        *self.answer.lock().unwrap() = Some(look);
        self.said.notify_all();
    }
}

/// UI-9: an answer of the disk after a query keeps the highlight of the query: not the line that has the old place in the
/// new lines.
#[test]
fn rs3_ui9_an_answer_of_the_disk_after_a_query_keeps_its_highlight() {
    let (work, person) = (Work::new(), Person::new());
    let (one, two) = (work.project("proj-one"), work.project("proj-dir/other"));
    let recent = crate::shell::recent::RecentFile::of(Some(&person.paths()));
    recent.add(&two).unwrap();
    head(&two, "ref: refs/heads/late\n");
    let mut desk = Desk::start(&person, Some(&one));
    desk.wait("the project is there", |desk| {
        desk.built() == [true] && desk.program.recent().0.len() == 2
    });
    let slow = Slow::at(&mut desk, &two);
    desk.run(RECENT_PROJECTS);
    let other = "other — …/proj-dir/other";
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(other));
    write(&mut desk, "proj");
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(other));
    slow.says(read_the_disk(&two));
    let (first, late) = (
        "proj-one — …/proj-one (this window)",
        "other — …/proj-dir/other — late",
    );
    work.wait(&mut desk, &[first, late]);
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(late));
}

/// UI-9, AR-4: the list opens at once whatever the disk does, and works; what the disk says after the limit is not shown.
#[test]
fn rs3_ui9_ar4_the_list_does_not_wait_for_the_disk() {
    let (work, person) = (Work::new(), Person::new());
    let (fast, late) = (work.project("fast"), work.project("late"));
    head(&fast, "ref: refs/heads/main\n");
    let recent = crate::shell::recent::RecentFile::of(Some(&person.paths()));
    recent.add(&late).unwrap();
    let mut desk = Desk::start(&person, Some(&fast));
    desk.wait("the project is there", |desk| {
        desk.built() == [true] && desk.program.recent().0.len() == 2
    });
    let slow = Slow::at(&mut desk, &late);
    desk.run(RECENT_PROJECTS);
    let open = [
        "Open…",
        "# Open Projects",
        "fast — …/fast — main (this window)",
        "# Recent Projects",
        "late — …/late",
    ];
    work.wait(&mut desk, &open);
    // The list works meanwhile.
    assert_eq!(work.chosen(&mut desk).as_deref(), Some(open[4]));
    let mut passed = 0.;
    while passed < LOOK_LIMIT {
        desk.front().rt.frame(0.1);
        passed += 0.1;
    }
    slow.says(Look {
        is_there: false,
        branch: Some("too-late".into()),
    });
    // Real time for the thread that waited.
    for _ in 0..20 {
        desk.frame();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(work.list(&mut desk), open, "too late: not shown");
    keys(&mut desk, "enter");
    desk.wait("the slow one opens", |desk| {
        desk.roots().iter().eq([&fast, &late])
    });
}

/// UI-9, UI-5: in the light and the dark theme every badge stands out of the title bar and of the list (2:1); the letters
/// on it are tested beside it.
#[test]
fn rs3_ui9_ui5_the_badges_can_be_seen_in_both_themes() {
    let rgb = |color: Color| {
        let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
        channel(color.r) << 16 | channel(color.g) << 8 | channel(color.b)
    };
    for look in [Colors::standard(false), Colors::standard(true)] {
        for background in [look.underlay(), look.popup()] {
            for color in BADGE_COLORS {
                let found = badge::tests::contrast(color, rgb(background));
                assert!(found >= 2., "#{color:06x} on {background:?}: {found:.2}");
            }
        }
    }
}

/// RS-12 (docs/decisions/0173): the name in the button is not bold; the list under it is an opaque card with a lens
/// before its query, and its highlighted line has the muted color of a selected row.
#[test]
fn rs12_ui9_the_button_and_its_list_look_as_in_main() {
    let (work, person) = (Work::new(), Person::new());
    let [alpha, _beta] = ["alpha", "beta"].map(|name| work.project(name));
    let mut desk = Desk::start(&person, Some(&alpha));
    desk.wait("the project is there", |desk| desk.built() == [true]);
    for dark in [false, true] {
        let rt = &mut desk.front().rt;
        rt.update(|s, _| s.look = crate::theme::Look::standard(dark));
        crate::testing::settle(rt, 2);
        let name = element(rt, BUTTON_NAME_ID).text_style.unwrap();
        assert_eq!((name.size, name.weight), (14., 400.));
        click(rt, BUTTON_ID);
        rt.frame(0.);
        let card = element(rt, LIST_ID);
        assert_eq!((card.fill.a, card.opacity), (1., 1.), "the first frame");
        crate::testing::settle(rt, 60);
        let look = rt.state.look.clone();
        assert_eq!(element(rt, LIST_ID).fill, look.popup());
        let elements = rt.elements();
        assert!(elements.iter().all(|it| it.backdrop_blur == 0.));
        let list = element(rt, LIST_ID);
        let mut lines = elements.iter().filter(|it| it.path.starts_with(&list.path));
        assert!(lines.any(|it| it.fill == look.selected_row()), "a line");
        click(rt, BUTTON_ID);
        crate::testing::settle(rt, 60);
    }
}

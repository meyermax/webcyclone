//! The tabs of a project that opens again meet a disk that changed meanwhile (REL-3, docs/decisions/0041, 0044).

use super::*;
use crate::projects::session::file;

/// The first run: the files open one after the other, `front` the last one in front, each caret in its place.
fn first_run(person: &Person, project: &Directory, files: &[(&str, u32, u32)], front: &str) {
    let mut desk = Desk::start(person, Some(project.root()));
    for (path, line, character) in files {
        desk.open_file(path);
        put_caret(&mut desk.front().rt, *line, *character);
    }
    desk.open_file(front);
    desk.quit();
}

/// The tabs of the project once they are open again.
fn opened_again(desk: &mut Desk) -> (Vec<String>, Option<String>) {
    desk.wait("the tabs are read", |desk| {
        !desk.front().rt.state.projects.is_restoring()
    });
    let (tabs, front) = tabs(&desk.front().rt);
    (tabs.into_iter().map(|(name, _)| name).collect(), front)
}

/// The tabs of the first project in the file of the set.
fn kept(person: &Person) -> Vec<String> {
    let text = std::fs::read_to_string(person.set()).unwrap();
    let file::Read::Saved(saved) = file::parse(&text) else {
        panic!("{text}");
    };
    let tabs = saved.projects[0].tabs.tabs.iter();
    tabs.map(|tab| tab.path.clone()).collect()
}

/// REL-3: a tab whose file is gone is not opened, nobody is asked or told; the tab after it is the current one, and the
/// one before it when it was the last.
#[test]
fn rs3_rel3_a_tab_whose_file_is_gone_is_not_opened_and_the_next_one_is_current() {
    let names = ["one.ts", "two.ts", "three.ts", "four.ts"];
    for (gone, current) in [("two.ts", "three.ts"), ("four.ts", "three.ts")] {
        let person = Person::new();
        let mut project = Directory::new("a");
        for name in names {
            project = project.file(name, "let a;\n");
        }
        first_run(&person, &project, &names.map(|name| (name, 0, 1)), gone);
        std::fs::remove_file(project.root().join(gone)).unwrap();
        let mut desk = Desk::start(&person, None);
        let (tabs, front) = opened_again(&mut desk);
        let left: Vec<&str> = names.into_iter().filter(|name| *name != gone).collect();
        assert_eq!(tabs, left);
        assert_eq!(front.as_deref(), Some(current), "{gone}");
        assert_eq!(messages(&desk.front().rt), [""; 0], "nobody is told");
    }
}

/// REL-3: a file that changed on the disk opens as it is there; a caret beyond its end is at its end, one beyond the end
/// of its line at the end of that line.
#[test]
fn rs3_rel3_a_file_that_changed_opens_as_it_is_with_the_caret_inside() {
    let person = Person::new();
    let project = Directory::new("a")
        .file("long.ts", "let a = 1;\nlet b = 2;\nlet c = 3;\n")
        .file("wide.ts", "let a = 1234567;\n");
    let files = [("long.ts", 2, 5), ("wide.ts", 0, 12)];
    first_run(&person, &project, &files, "wide.ts");
    let project = project
        .file("long.ts", "let a = 1;\n")
        .file("wide.ts", "let a;\n");
    let mut desk = Desk::start(&person, None);
    opened_again(&mut desk);
    let carets = tabs(&desk.front().rt).0;
    let expected = [
        ("long.ts".to_owned(), Position::new(1, 0)),
        ("wide.ts".to_owned(), Position::new(0, 6)),
    ];
    assert_eq!(carets, expected);
    let text = desk.front().rt.state.editor.tabs[0].edit.text.clone();
    assert_eq!(text, project.read("long.ts"), "what is on the disk");
}

/// REL-3: a tab whose file the disk refuses to read is not opened, and it stays in the set for the next run.
#[cfg(unix)]
#[test]
fn rs3_rel3_a_tab_the_disk_refuses_to_read_stays_in_the_set() {
    use std::os::unix::fs::PermissionsExt as _;
    let person = Person::new();
    let project = Directory::new("a")
        .file("a.ts", "let a;\n")
        .file("b.ts", "let b;\n");
    first_run(&person, &project, &[("a.ts", 0, 1), ("b.ts", 0, 1)], "a.ts");
    let refused = project.root().join("b.ts");
    let mode = |mode| {
        let permissions = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&refused, permissions).unwrap();
    };
    mode(0o000);
    if std::fs::read(&refused).is_ok() {
        mode(0o644);
        eprintln!("SKIPPED: the person of the test reads files without permission");
        return;
    }
    let mut desk = Desk::start(&person, None);
    assert_eq!(
        opened_again(&mut desk).0,
        ["a.ts"],
        "the one that can be read"
    );
    desk.quit();
    assert_eq!(kept(&person), ["a.ts", "b.ts"], "the other one is kept");
    mode(0o644);
    let mut desk = Desk::start(&person, None);
    assert_eq!(opened_again(&mut desk).0, ["a.ts", "b.ts"]);
}

/// REL-3, SEC-2: tabs named out of the project — `..`, an absolute name, a symbolic link to a file outside — open
/// nothing; a link inside the project is a file of the project. A root that is a file is no project.
#[cfg(unix)]
#[test]
fn rs3_rel3_sec2_names_out_of_the_project_open_nothing() {
    use std::os::unix::fs::symlink;
    let person = Person::new();
    let outside = Directory::new("outside").file("secret.txt", "secret\n");
    let project = Directory::new("a")
        .file("in.ts", "let a;\n")
        .file("sub/deep.ts", "let d;\n")
        .file("target.ts", "let t;\n");
    let root = project.root();
    let secret = outside.root().join("secret.txt");
    symlink(&secret, root.join("out-link.txt")).unwrap();
    symlink(root.join("target.ts"), root.join("in-link.ts")).unwrap();
    // From `work-…/a` to `work-…/outside`.
    let holder = outside.root().parent().unwrap().file_name().unwrap();
    let up = format!("../../{}/outside/secret.txt", holder.to_str().unwrap());
    assert!(root.join(&up).exists(), "the name leads to the file");
    // An absolute name is no name of the project, wherever it leads.
    let absolute = root.join("target.ts");
    let names = [
        absolute.to_str().unwrap(),
        up.as_str(),
        secret.to_str().unwrap(),
        "out-link.txt",
        "sub/../../x",
        "./in.ts",
        "in.ts",
        "in-link.ts",
        "sub/deep.ts",
        "",
    ];
    let names: Vec<String> = names
        .iter()
        .map(|path| format!("{{ path = {path:?} }}"))
        .collect();
    let file = root.join("in.ts");
    let set = format!(
        "version = 1\nopen = [{file:?}, {root:?}]\nactive = {root:?}\n[[project]]\nroot = {root:?}\ntab = [{}]\n",
        names.join(", ")
    );
    std::fs::create_dir_all(person.paths().data_dir()).unwrap();
    std::fs::write(person.set(), set).unwrap();
    let mut desk = Desk::start(&person, None);
    assert_eq!(desk.roots(), [root], "a file is no project");
    let (tabs, _) = opened_again(&mut desk);
    assert_eq!(tabs, ["in.ts", "in-link.ts", "sub/deep.ts"]);
    // The file of the set gives no absolute name; one from elsewhere opens nothing either.
    let paths = desk
        .front()
        .rt
        .state
        .project
        .as_ref()
        .unwrap()
        .paths
        .clone();
    let place = file::TabPlace {
        path: absolute.to_str().unwrap().to_owned(),
        caret: Position::new(0, 0),
        scroll: (0., 0.),
        is_pinned: false,
    };
    let read = session::read_tabs(&paths, vec![place]);
    assert!(matches!(read[..], [session::Tab::Gone(_)]));
}

/// REL-3: a file outside of the project that the person looks at is not among the tabs of the next run.
#[test]
fn rs3_rel3_a_file_outside_of_the_project_is_not_kept() {
    let person = Person::new();
    let outside = Directory::new("outside").file("other.ts", "let o;\n");
    let project = Directory::new("a").file("in.ts", "let a;\n");
    let other = outside.root().join("other.ts");
    let mut desk = Desk::start(&person, Some(project.root()));
    desk.open_file("in.ts");
    desk.open_file(other.to_str().unwrap());
    assert_eq!(tabs(&desk.front().rt).0.len(), 2);
    desk.quit();
    assert_eq!(kept(&person), ["in.ts"]);
    let written = std::fs::read_to_string(person.set()).unwrap();
    assert!(!written.contains("other.ts"), "{written}");
}

/// REL-3: a file the person opened while the tabs were read stays as it is, in front.
#[test]
fn rs3_rel3_what_the_person_opened_meanwhile_stays_as_it_is() {
    let person = Person::new();
    let text = "let a;\nlet b;\nlet c;\n";
    let project = Directory::new("a")
        .file("one.ts", text)
        .file("two.ts", text);
    first_run(
        &person,
        &project,
        &[("one.ts", 1, 1), ("two.ts", 2, 1)],
        "two.ts",
    );
    let mut desk = Desk::start(&person, None);
    opened_again(&mut desk);
    // The person closed the second one and is at the start of the first; the same tabs come again, late.
    let left = desk
        .program
        .project(&desk.key_of(project.root()))
        .unwrap()
        .1;
    desk.front().rt.update(|s, _| {
        let two = s.editor.named("two.ts").unwrap().id;
        editor::close(&mut s.editor, two);
    });
    put_caret(&mut desk.front().rt, 0, 0);
    let mut late = left;
    late.tabs.tabs = ["one.ts", "two.ts"]
        .map(|path| file::TabPlace {
            path: path.into(),
            caret: Position::new(2, 1),
            scroll: (0., 0.),
            is_pinned: false,
        })
        .to_vec();
    late.tabs.active = Some("two.ts".into());
    desk.front().rt.update(move |s, _| here::put_back(s, late));
    desk.wait("the late tabs", |desk| {
        !desk.front().rt.state.projects.is_restoring()
    });
    let expected = [
        ("one.ts".to_owned(), Position::new(0, 0)),
        ("two.ts".to_owned(), Position::new(2, 1)),
    ];
    let front = Some("one.ts".to_owned());
    assert_eq!(tabs(&desk.front().rt), (expected.to_vec(), front));
}

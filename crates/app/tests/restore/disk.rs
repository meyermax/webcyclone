//! REL-3, decision 9 of the plan, SEC-2: what is not on the disk any more, a file of the set that is not
//! one, names outside of the projects, a window that does not fit, a project that is not trusted.

use std::path::PathBuf;

use gpui_kit::{Bounds, TestAppContext, WindowBounds, point, px, size};
use webcyclone_core::{
    Registry, TrustLevel,
    api::{
        Host,
        errors::ApiError,
        processes::{ProcessCommand, Processes as _},
        text::Position,
    },
    testing::{plugin, process, wait},
};

use crate::support::{Project, Run, User};

/// The set of the last run, written by hand: `projects` are tables of `[[project]]`.
fn write_session(user: &User, open: &[&std::path::Path], projects: &str) {
    let open: Vec<_> = open
        .iter()
        .map(|root| format!("{:?}", root.to_str().unwrap()))
        .collect();
    let text = format!("version = 1\nopen = [{}]\n{projects}", open.join(", "));
    std::fs::write(user.session(), text).unwrap();
}

/// A project of the set as the file says it, with one tab.
fn project_with_tab(root: &std::path::Path, path: &str, line: u32, character: u32) -> String {
    format!(
        "[[project]]\nroot = {:?}\nactive-tab = {path:?}\ntab = [{{ path = {path:?}, line = {line}, character = {character} }}]\n",
        root.to_str().unwrap()
    )
}

fn one_message(run: &Run, window: gpui_kit::AnyWindowHandle) -> String {
    let messages = run.messages(window);
    assert_eq!(messages.len(), 1, "{messages:?}");
    messages.into_iter().next().unwrap()
}

/// REL-3: a project of the set whose directory is gone is left out of the start and of the set; the user is
/// told so with its path in the project in front.
#[gpui_kit::test]
fn rel3_a_project_whose_directory_is_gone_is_left_out_and_told(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let mut b = Project::new(&[("b.ts", "let b;\n")]);
    let gone = b.root.clone();
    write_session(&user, &[&gone, &a.root], "");
    b.remove();

    let run = user.launch(None, cx);
    assert_eq!(run.roots(), vec![a.root.clone()]);
    let in_a = run.app(&a.root);
    let message = one_message(&run, in_a.window);
    assert!(message.contains(gone.to_str().unwrap()), "{message}");
    assert!(message.contains("not there any more"), "{message}");
    run.quit(&in_a);
    let text = std::fs::read_to_string(user.session()).unwrap();
    assert!(
        !text.contains(gone.to_str().unwrap()),
        "out of the set:\n{text}"
    );
}

/// REL-3, UI-8: when no project of the set is there and no directory is named, the window without a project
/// opens, and the user is told there.
#[gpui_kit::test]
fn rel3_when_no_project_of_the_set_is_there_the_window_without_a_project_tells(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let mut b = Project::new(&[("b.ts", "let b;\n")]);
    let gone = b.root.clone();
    write_session(&user, &[&gone], "");
    b.remove();

    let run = user.launch(None, cx);
    assert_eq!(run.roots(), Vec::<PathBuf>::new());
    let here = run.welcome().expect("the window without a project");
    let message = one_message(&run, here);
    assert!(message.contains(gone.to_str().unwrap()), "{message}");
}

/// REL-3: a tab whose file is gone is not opened, nobody is asked or told; the tab after it is the current
/// one.
#[gpui_kit::test]
fn rel3_a_tab_whose_file_is_gone_is_not_opened_and_the_next_one_is_current(
    cx: &mut TestAppContext,
) {
    let user = User::new();
    let a = Project::new(&[
        ("one.ts", "1\n"),
        ("two.ts", "2\n"),
        ("three.ts", "3\n"),
        ("four.ts", "4\n"),
    ]);
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    for path in ["one.ts", "two.ts", "three.ts", "four.ts"] {
        first.open(&in_a, path, 0, 1);
    }
    first.open(&in_a, "two.ts", 0, 1);
    assert_eq!(first.layout(&in_a), "[one.ts two.ts*! three.ts four.ts]");
    first.quit(&in_a);
    std::fs::remove_file(a.root.join("two.ts")).unwrap();

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(second.layout(&in_a), "[one.ts three.ts*! four.ts]");
    assert_eq!(second.messages(in_a.window), [""; 0], "nobody is told");
    assert!(!second.asks(in_a.window), "nobody is asked");
}

/// REL-3: a file that changed on the disk opens as it is there; a caret beyond its end is at its end, one
/// beyond the end of its line at the end of that line.
#[gpui_kit::test]
fn rel3_a_file_that_changed_opens_as_it_is_with_the_caret_inside(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[
        ("long.ts", "let a = 1;\nlet b = 2;\nlet c = 3;\n"),
        ("wide.ts", "let a = 1234567;\n"),
    ]);
    let first = user.launch(Some(&a.root), cx);
    let in_a = first.app(&a.root);
    first.open(&in_a, "long.ts", 2, 5);
    first.open(&in_a, "wide.ts", 0, 12);
    first.quit(&in_a);
    a.write("long.ts", "let a = 1;\n");
    a.write("wide.ts", "let a;\n");

    let second = user.launch(None, cx);
    let in_a = second.app(&a.root);
    assert_eq!(
        second.carets(&in_a),
        [
            ("long.ts".to_owned(), Position::new(1, 0)),
            ("wide.ts".to_owned(), Position::new(0, 6)),
        ]
    );
    let text = second.cx.read(|cx| {
        let document = in_a.tabs.read(cx).document("long.ts").unwrap().clone();
        document.read(cx).editor().read(cx).text().to_string()
    });
    assert_eq!(text, "let a = 1;\n", "what is on the disk");
}

/// REL-3: a file of the set that is not TOML does not stop the start: the named project opens, the user is
/// told, and the next write replaces the file.
#[gpui_kit::test]
fn rel3_a_broken_file_of_the_set_starts_without_it(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    std::fs::write(user.session(), "version = 1\nopen = [\"/x\"\n[[project]\n").unwrap();
    let run = user.launch(Some(&a.root), cx);
    assert_eq!(run.roots(), vec![a.root.clone()]);
    let in_a = run.app(&a.root);
    let message = one_message(&run, in_a.window);
    assert!(message.contains("cannot be read"), "{message}");
    assert!(
        message.contains(user.session().to_str().unwrap()),
        "{message}"
    );
    run.quit(&in_a);
    let text = std::fs::read_to_string(user.session()).unwrap();
    assert!(text.parse::<toml::Table>().is_ok(), "written anew:\n{text}");
}

/// REL-3: an empty file of the set is as a broken one.
#[gpui_kit::test]
fn rel3_an_empty_file_of_the_set_starts_without_it(cx: &mut TestAppContext) {
    let user = User::new();
    std::fs::write(user.session(), "").unwrap();
    let run = user.launch(None, cx);
    assert_eq!(run.roots(), Vec::<PathBuf>::new());
    let here = run.welcome().expect("the window without a project");
    let message = one_message(&run, here);
    assert!(message.contains("it is empty"), "{message}");
}

/// REL-3: a file of the set of megabytes is not read: no set is that big.
#[gpui_kit::test]
fn rel3_a_file_of_the_set_of_megabytes_is_not_read(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let mut text = format!("version = 1\nopen = [{:?}]\n", a.root.to_str().unwrap());
    text.push_str(&format!("# {}\n", "x".repeat(3 << 20)));
    std::fs::write(user.session(), text).unwrap();
    let run = user.launch(None, cx);
    assert_eq!(
        run.roots(),
        Vec::<PathBuf>::new(),
        "the project in it is not opened"
    );
    let here = run.welcome().expect("the window without a project");
    let message = one_message(&run, here);
    assert!(message.contains("bytes, more than"), "{message}");
}

/// REL-3: a file of a newer version is neither read nor written over: the newer WebCyclone finds it as it
/// left it.
#[gpui_kit::test]
fn rel3_a_file_of_the_set_of_a_newer_version_is_neither_read_nor_written(cx: &mut TestAppContext) {
    let user = User::new();
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let newer = format!(
        "version = 2\nopen = [{:?}]\nsomething = \"new\"\n",
        a.root.to_str().unwrap()
    );
    std::fs::write(user.session(), &newer).unwrap();
    let run = user.launch(None, cx);
    assert_eq!(run.roots(), Vec::<PathBuf>::new());
    let here = run.welcome().expect("the window without a project");
    let message = one_message(&run, here);
    assert!(message.contains("a newer WebCyclone"), "{message}");
    let in_a = run.open_project(&user, &a.root);
    run.wait(5);
    run.quit(&in_a);
    assert_eq!(std::fs::read_to_string(user.session()).unwrap(), newer);
}

/// REL-3, SEC-2: tabs named out of the project — `..`, an absolute name, a symbolic link to a file outside —
/// open nothing; a link inside the project is a file of the project. A root that is a file is no project.
#[gpui_kit::test]
fn rel3_names_out_of_the_project_open_nothing(cx: &mut TestAppContext) {
    let user = User::new();
    let outside = Project::new(&[("secret.txt", "secret\n")]);
    let a = Project::new(&[
        ("in.ts", "let a;\n"),
        ("sub/deep.ts", "let d;\n"),
        ("target.ts", "let t;\n"),
    ]);
    let secret = outside.root.join("secret.txt");
    std::os::unix::fs::symlink(&secret, a.root.join("out-link.txt")).unwrap();
    std::os::unix::fs::symlink(a.root.join("target.ts"), a.root.join("in-link.ts")).unwrap();
    let up = format!(
        "../{}/secret.txt",
        outside.root.file_name().unwrap().to_str().unwrap()
    );
    let a_file = a.root.join("in.ts");
    let tabs = [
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
    let tabs: Vec<_> = tabs
        .iter()
        .map(|path| format!("{{ path = {path:?} }}"))
        .collect();
    let projects = format!(
        "[[project]]\nroot = {:?}\ntab = [{}]\n",
        a.root.to_str().unwrap(),
        tabs.join(", ")
    );
    write_session(&user, &[&a_file, &a.root], &projects);

    let run = user.launch(None, cx);
    assert_eq!(run.roots(), vec![a.root.clone()], "a file is no project");
    let in_a = run.app(&a.root);
    let opened: Vec<_> = run.tabs(&in_a).into_iter().map(|tab| tab.path).collect();
    assert_eq!(opened, ["in.ts", "in-link.ts", "sub/deep.ts"]);
    let documents = run.cx.read(|cx| in_a.tabs.read(cx).documents().len());
    assert_eq!(documents, 3, "nothing else is open");
    assert!(!run.asks(in_a.window));
}

/// REL-3: a window opens where it was; one that would not be whole on the display is moved onto it, and
/// one bigger than the display is made smaller; one of a display that is gone opens on the main one.
#[gpui_kit::test]
fn rel3_a_window_opens_where_it_was_and_whole_on_the_display(cx: &mut TestAppContext) {
    let user = User::new();
    let [a, b, c] =
        ["a", "b", "c"].map(|name| Project::new(&[(&format!("{name}.ts")[..], "let x;\n")]));
    let window = |root: &std::path::Path, x: f32, y: f32, width: f32, height: f32| {
        format!(
            "[[project]]\nroot = {:?}\nwindow = {{ x = {x}, y = {y}, width = {width}, height = {height}, display = \"gone\" }}\n",
            root.to_str().unwrap()
        )
    };
    let projects = [
        window(&a.root, 100., 120., 900., 600.),
        window(&b.root, 1700., -40., 900., 600.),
        window(&c.root, 10., 10., 5000., 5000.),
    ];
    write_session(&user, &[&a.root, &b.root, &c.root], &projects.concat());

    let run = user.launch(None, cx);
    let at = |x: f32, y: f32, width: f32, height: f32| {
        WindowBounds::Windowed(Bounds::new(
            point(px(x), px(y)),
            size(px(width), px(height)),
        ))
    };
    // The display of the tests: 1920 × 1080. A window that draws its title bar is higher by it (UI-9).
    let title = f32::from(run.under_the_title());
    assert_eq!(
        run.bounds(run.window_of(&a.root)),
        at(100., 120., 900., 600. + title)
    );
    assert_eq!(
        run.bounds(run.window_of(&b.root)),
        at(1020., 0., 900., 600. + title)
    );
    assert_eq!(run.bounds(run.window_of(&c.root)), at(0., 0., 1920., 1080.));
}

const PROCESS: &str = "programs.server";

/// The built-in plugins and `programs`, which may run a program of the project.
fn with_a_process(registry: &Registry, host: &Host) -> Vec<ApiError> {
    let mut errors = webcyclone_app::register_builtin_plugins(registry, host);
    let programs = plugin("programs", vec![process(PROCESS).into()]);
    errors.extend(registry.register(programs, TrustLevel::BuiltIn).err());
    errors
}

/// The processes this test started, but `ps` that lists them.
fn children() -> Vec<u32> {
    // By its path, not by its name: a name is looked for in every directory of `PATH`, and each directory
    // without the program is a start that fails — for a moment a child of the test with the name of the test,
    // which the list would count (docs/decisions/0123).
    let ps = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pid=,ppid="])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let ps_id = ps.id();
    let listed = ps.wait_with_output().unwrap();
    let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
    let me = std::process::id();
    let children = listed.lines().filter_map(|line| {
        let mut numbers = line.split_whitespace().map(|number| number.parse::<u32>());
        let (Some(Ok(pid)), Some(Ok(parent))) = (numbers.next(), numbers.next()) else {
            return None;
        };
        (parent == me && pid != ps_id).then_some(pid)
    });
    children.collect()
}

/// SEC-2: a project of the set that is not trusted runs nothing: while it waits it has no parts at all,
/// the start asks nothing in any window, and shown it is not trusted, its programs are refused, and the
/// question is the one of its own window when the user asks for it. The trusted one is trusted from the
/// list, as when it is opened.
#[gpui_kit::test]
fn rel3_sec2_a_project_of_the_set_that_is_not_trusted_runs_nothing(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let mut user = User::new();
    user.register_plugins = with_a_process;
    let a = Project::new(&[("a.ts", "let a;\n")]);
    let b = Project::new(&[
        ("b.ts", "let b;\n"),
        ("tools/server", "#!/bin/sh\nexec sleep 30\n"),
    ]);
    let server = b.root.join("tools/server");
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).unwrap();
    user.trust(&[&a.root]);
    write_session(
        &user,
        &[&b.root, &a.root],
        &[
            project_with_tab(&b.root, "b.ts", 0, 1),
            project_with_tab(&a.root, "a.ts", 0, 1),
        ]
        .concat(),
    );
    std::fs::write(
        user.session(),
        std::fs::read_to_string(user.session()).unwrap().replace(
            "open = [",
            &format!("active = {:?}\nopen = [", a.root.to_str().unwrap()),
        ),
    )
    .unwrap();

    let run = user.launch(None, cx);
    assert_eq!(run.built(), [false, true]);
    let in_a = run.app(&a.root);
    run.wait(1);
    assert!(in_a.trust.is_trusted(), "from the list of trusted projects");
    for root in [&a.root, &b.root] {
        assert!(
            !run.asks(run.window_of(root)),
            "nothing is asked at the start"
        );
    }
    assert_eq!(children(), [0u32; 0], "nothing runs");

    run.show(&b.root);
    let in_b = run.app(&b.root);
    run.wait(1);
    assert!(!in_b.trust.is_trusted());
    assert_eq!(children(), [0u32; 0], "nothing runs");
    let program = ProcessCommand {
        program: "tools/server".into(),
        arguments: Vec::new(),
        directory: None,
        environment: Vec::new(),
        argv0: None,
        terminal: None,
    };
    let started = wait(in_b.processes.start(PROCESS.into(), program.clone()));
    let refused = started.map(drop).expect_err("not trusted");
    assert_eq!(refused.code, "processes.untrusted", "{refused:?}");
    // The one that is trusted may run its programs.
    let started = wait(in_a.processes.start(PROCESS.into(), program));
    assert_eq!(
        started.map(drop).err().map(|error| error.code),
        Some("processes.cannot-start".to_owned()),
        "no such program in A, but it is not refused"
    );
    run.execute(&in_b, webcyclone_app::TRUST_PROJECT, Vec::new());
    assert!(run.asks(in_b.window), "the question in its own window");
    assert!(!run.asks(in_a.window));
}

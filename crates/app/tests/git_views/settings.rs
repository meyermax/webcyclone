//! The pages of git in the settings window, and the question about a file that a person made in the window (G56,
//! docs/decisions/0199), with the real program and the real git.

use webcyclone_app::{
    program::{PluginStartup, Program, ProgramStartup},
    register_builtin_plugins, register_builtin_views,
};
use webcyclone_core::{UserPath, api::commands::Argument};
use webcyclone_ui::{
    plugin::OPEN_SETTINGS,
    projects::desk::{Desk, Directory, Making, Person},
    settings_window::{
        self, field_key,
        pages::Page,
        tested::{said_key, test_key},
    },
    testing::{click, element_text, press_keys, settle, type_text},
};

use crate::git_views::kit::{
    FILE, HEAD, execute, git, has, quit, repository, trusted, wait_for, window,
};

const PATH: &str = "git.path";

/// GT-205, GT-206: the page Git says which git it is as soon as it is there; a path that is no git is refused under the
/// field, and Test looks at the field as it is.
#[test]
fn g56_gt205_the_page_says_which_git_it_is() {
    let person = Person::new();
    let project = Directory::new("work").file(FILE, HEAD);
    git(project.root(), &["init", "-q"]);
    let behind = ProgramStartup {
        user: Some(person.paths()),
        plugins: PluginStartup {
            user_path: Some(UserPath::given("/usr/bin:/bin:/usr/sbin:/sbin")),
            ..PluginStartup::default()
        },
        control: None,
        runtime: None,
        secrets: None,
    };
    let making = Making {
        behind: Some(Box::new(move |main| Program::start(main, behind))),
        plugins: register_builtin_plugins,
        with_views: register_builtin_views,
        ..Making::default()
    };
    let mut desk = Desk::start_as(&person, Some(project.root()), making);
    desk.wait("the project", |desk| desk.built() == [true]);
    desk.run(OPEN_SETTINGS);
    desk.settle(2);
    settings_window::show_page(&mut desk.front().rt.state, Page::GIT);
    let said = |desk: &mut Desk| element_text(&desk.front().rt, &said_key(PATH));
    desk.wait("the version", |desk| {
        said(desk).is_some_and(|words| words.contains("Version 2."))
    });
    let rt = &mut desk.front().rt;
    assert!(has(rt, &field_key("git.push-window-after-commit")));
    for list in [
        "git.push-rejected-update",
        "git.update-method",
        "git.fetch-every",
        "git.fetch-tags",
        "git.push-tags",
    ] {
        let list = format!("{}-trigger", field_key(list));
        assert!(has(rt, &list), "{list}");
    }
    assert!(has(rt, "button-git.configure-gpg-key"));

    click(rt, &field_key(PATH));
    press_keys(rt, "cmd-a");
    type_text(rt, "/nowhere/git");
    settle(rt, 2);
    click(rt, &test_key(PATH));
    desk.wait("the refusal", |desk| {
        said(desk).is_some_and(|words| words.contains("not found"))
    });
    desk.quit();
}

/// GT-204: a file that a person makes in the window is asked about, and the button of the question adds it.
#[test]
fn g56_gt204_a_file_of_the_window_is_asked_about() {
    let project = repository();
    trusted(&project);
    let mut rt = window(&project);
    let path = vec![Argument::new("path", "src/new.ts")];
    execute(&mut rt, "editor.create-file", path);
    let asked = "src/new.ts is not in Git yet";
    wait_for(&mut rt, "the question", |rt| {
        let mut elements = rt.elements().into_iter();
        elements.any(|element| element.text.as_deref() == Some(asked))
    });
    execute(&mut rt, "git.add-new-files", Vec::new());
    wait_for(&mut rt, "the file in the index", |_| {
        git(project.root(), &["ls-files"]).contains("src/new.ts")
    });
    quit(rt);
}

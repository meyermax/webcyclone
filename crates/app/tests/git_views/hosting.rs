//! The page of a place on the hosting of the repository, from the menus of the window (G31, U35, docs/decisions/0199).
//! No page opens in the browser of the machine: the window of a test writes the links down (`TestProject::links`).

use webcyclone_core::api::{commands::Argument, notifications::Notifications as _};
use webcyclone_ui::{editor::menu::open_in::HOSTING, testing::open_file};

use crate::git_views::kit::{FILE, execute, git, quit, repository, wait_for, window};

/// G31, U35: Open In ▸ GitHub or GitLab asks the plugin git, which knows the GitLab of a company, the pages of
/// directories, and that a commit is not on the server yet: for the text and for a row of the window Project.
#[test]
fn g31_u35_the_window_asks_git_for_the_page() {
    let project = repository();
    let root = project.root();
    let remote = "git@git.example.com:shop/web.git";
    git(root, &["remote", "add", "origin", remote]);
    // As a fetch left it: the server has the commit before the last one, whose files are others.
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    std::fs::write(root.join(FILE), "let other;\n").unwrap();
    git(root, &["commit", "-q", "-am", "second"]);
    let head = git(root, &["rev-parse", "HEAD"]);
    let head = head.trim();
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    let said = format!("the commit {} is not on origin", &head[..8]);
    for arguments in [Vec::new(), vec![Argument::new("element", "src")]] {
        // The window hears of a hidden card a little later, and one of its start may come only now.
        wait_for(&mut rt, "no cards", |rt| {
            let store = &rt.state.project.as_ref().unwrap().services.notifications;
            let cards = &rt.state.shell.cards.notifications;
            for card in cards {
                store.hide(card.id.clone()).unwrap();
            }
            cards.is_empty()
        });
        execute(&mut rt, HOSTING, arguments);
        wait_for(&mut rt, "why there is no page", |rt| {
            let cards = &rt.state.shell.cards.notifications;
            cards.iter().any(|card| card.text.contains(&said))
        });
    }
    assert_eq!(project.links(), Vec::<String>::new());

    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    execute(&mut rt, HOSTING, vec![Argument::new("element", "src")]);
    wait_for(&mut rt, "the page of the directory", |_| {
        !project.links().is_empty()
    });
    let page = format!("https://git.example.com/shop/web/-/tree/{head}/src");
    assert_eq!(project.links(), [page]);
    assert!(
        rt.take_url_requests().is_empty(),
        "the window opens none itself"
    );
    quit(rt);
}

//! The page of a place on the hosting of the repository, from the menus of the window (G31, U35, docs/decisions/0199).
//! Nothing here is on a remote, so that no page opens in the browser of the machine.

use webcyclone_core::api::{commands::Argument, notifications::Notifications as _};
use webcyclone_ui::{
    editor::menu::open_in::HOSTING,
    testing::{open_file, settle},
};

use crate::kit::{FILE, execute, git, quit, repository, wait_for, window};

/// G31, U35: Open In ▸ GitHub or GitLab asks the plugin git, which knows the GitLab of a company, the pages of
/// directories, and that a commit is not on the server yet: for the text and for a row of the window Project.
#[test]
fn g31_u35_the_window_asks_git_for_the_page() {
    let project = repository();
    let root = project.root();
    let remote = "git@git.example.com:shop/web.git";
    git(root, &["remote", "add", "origin", remote]);
    let head = git(root, &["rev-parse", "HEAD"]);
    let mut rt = window(&project);
    open_file(&mut rt, FILE);
    let said = format!("the commit {} is not on origin", &head[..8]);
    for arguments in [Vec::new(), vec![Argument::new("element", "src")]] {
        let store = &rt.state.project.as_ref().unwrap().services.notifications;
        for card in &rt.state.shell.cards.notifications {
            store.hide(card.id.clone()).unwrap();
        }
        settle(&mut rt, 2);
        assert!(rt.state.shell.cards.notifications.is_empty());
        execute(&mut rt, HOSTING, arguments);
        wait_for(&mut rt, "why there is no page", |rt| {
            let cards = &rt.state.shell.cards.notifications;
            cards.iter().any(|card| card.text.contains(&said))
        });
    }
    assert!(rt.take_url_requests().is_empty());
    quit(rt);
}

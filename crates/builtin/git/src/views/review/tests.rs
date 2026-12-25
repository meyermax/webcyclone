//! The window Merge Requests with a source of the test instead of a server (G27): the login, the list and its filters.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use rune::{Key, Runtime};
use webcyclone_plugin_api::BoxFuture;

use super::{
    super::testing::{
        FakeHost, Stage as Screened, click, double_click, element, focus, found, is_checked,
        is_off, is_selected, label, press, right_click, rows_of, run, settle, stage_of, told,
        words_of,
    },
    *,
};
use crate::{
    log::LogState,
    review::{
        Place, Project, ReviewState,
        accounts::Account,
        commands::{ACCOUNTS, By, CLEAR, MAKE_TOKEN, of_mine},
        model::{Filter, Label, Mine, Page, Person, Review, Stage},
        server::Trouble,
    },
};

const ADDRESS: &str = "http://localhost:8080";

fn person(login: &str, name: &str) -> Person {
    Person {
        id: 7,
        login: login.into(),
        name: name.into(),
    }
}

fn logged_in() -> Place {
    Place::LoggedIn(Project {
        account: Account {
            kind: Kind::GitLab,
            address: ADDRESS.into(),
            person: person("ivanova", "Анна Иванова"),
        },
        path: "shop/site".into(),
    })
}

fn logged_out() -> Place {
    Place::LoggedOut {
        kind: Kind::GitLab,
        address: ADDRESS.into(),
    }
}

fn review(number: u64, title: &str) -> Review {
    Review {
        number,
        title: title.into(),
        author: person("petrov", "Пётр Петров"),
        source: format!("feature-{number}"),
        target: "main".into(),
        updated: 1_700_000_000,
        address: format!("{ADDRESS}/shop/site/-/merge_requests/{number}"),
        ..Review::default()
    }
}

type Asked = (Filter, u32);

struct Fake {
    place: Mutex<Result<Place, String>>,
    /// What the server answers a login.
    login: Mutex<Result<(), Trouble>>,
    tokens: Mutex<Vec<(String, String)>>,
    /// The pages of the list; one that is not there is an error of the server.
    pages: Mutex<Vec<Page>>,
    trouble: Mutex<Option<Trouble>>,
    asked: Mutex<Vec<Asked>>,
    /// The readings wait for the news of `gate`.
    is_held: AtomicBool,
    gate: Arc<LogState>,
    state: Arc<ReviewState>,
}

impl ReviewSource for Fake {
    fn place(&self) -> BoxFuture<'static, Result<Place, String>> {
        let place = self.place.lock().unwrap().clone();
        Box::pin(async move { place })
    }

    fn log_in(
        &self,
        _kind: Kind,
        address: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        self.tokens.lock().unwrap().push((address, token));
        let answer = self.login.lock().unwrap().clone();
        if answer.is_ok() {
            *self.place.lock().unwrap() = Ok(logged_in());
            *self.trouble.lock().unwrap() = None;
        }
        Box::pin(async move { answer })
    }

    fn reviews(
        &self,
        _project: &Project,
        filter: &Filter,
        page: u32,
    ) -> BoxFuture<'static, Result<Page, Trouble>> {
        self.asked.lock().unwrap().push((filter.clone(), page));
        let pages = self.pages.lock().unwrap();
        let page = pages.get(page as usize - 1).cloned().unwrap_or_default();
        let answer = match self.trouble.lock().unwrap().clone() {
            Some(trouble) => Err(trouble),
            None => Ok(page),
        };
        let gate = self.is_held.load(Ordering::SeqCst);
        let gate = gate.then(|| (self.gate.clone(), self.gate.seen()));
        Box::pin(async move {
            if let Some((gate, seen)) = gate {
                gate.after(seen).await;
            }
            answer
        })
    }

    fn state(&self) -> &Arc<ReviewState> {
        &self.state
    }
}

struct Opened {
    rt: Runtime<Screened>,
    host: Rc<FakeHost>,
    source: Arc<Fake>,
}

fn opened(place: Place, pages: Vec<Page>) -> Opened {
    let source = Arc::new(Fake {
        place: Mutex::new(Ok(place)),
        login: Mutex::new(Ok(())),
        tokens: Mutex::default(),
        pages: Mutex::new(pages),
        trouble: Mutex::default(),
        asked: Mutex::default(),
        is_held: AtomicBool::new(false),
        gate: LogState::new(),
        state: Arc::default(),
    });
    let view = Rc::new(ReviewsWindow::new(source.clone()));
    let (mut rt, host) = stage_of(view, (420., 600.), false);
    settle(&mut rt, 4);
    Opened { rt, host, source }
}

fn page(reviews: Vec<Review>) -> Page {
    Page {
        reviews,
        next: None,
    }
}

impl Opened {
    fn rows(&self) -> Vec<String> {
        let rows = rows_of(&self.rt, LIST);
        let rows = rows.iter().map(|row| words_of(&self.rt, row).join(" | "));
        rows.collect()
    }

    fn status(&self) -> String {
        label(&self.rt, STATUS).unwrap_or_default()
    }

    fn type_text(&mut self, text: &str) {
        for sign in text.chars() {
            press(&mut self.rt, Key::Text(sign.to_string()));
        }
    }

    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut *self.source.asked.lock().unwrap())
    }

    fn tokens(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.source.tokens.lock().unwrap())
    }

    /// Everything a reader of the screen is told, as a text.
    fn told(&self) -> String {
        format!("{:?}", self.rt.accessibility_json())
    }
}

/// GT-182: a row has the title, its marks, the number, the author, the date, the comments and the labels.
#[test]
fn g27_gt182_a_row_says_what_a_merge_request_is() {
    let mut window = opened(
        logged_in(),
        vec![page(vec![
            Review {
                is_new: true,
                is_draft: true,
                has_conflicts: true,
                comments: 3,
                labels: vec![
                    Label {
                        name: "bug".into(),
                        color: Some([255, 0, 0]),
                    },
                    Label {
                        name: "shop".into(),
                        color: None,
                    },
                ],
                ..review(12, "Pay by card")
            },
            Review {
                comments: 1,
                stage: Stage::Merged,
                has_conflicts: true,
                ..review(9, "Round the sum")
            },
        ])],
    );
    let rows = window.rows();
    assert_eq!(rows.len(), 2);
    assert!(rows[0].starts_with("Pay by card | Conflicts | Draft | !12  Пётр Петров  "));
    assert!(rows[0].ends_with("  3 comments | bug | shop"), "{rows:?}");
    // What is merged has no conflicts any more.
    assert!(
        rows[1].starts_with("Round the sum | Merged | !9  "),
        "{rows:?}"
    );
    assert!(rows[1].ends_with("  1 comment"), "{rows:?}");
    let spoken = label(&window.rt, &review_key(12)).unwrap();
    assert!(
        spoken.contains(", New, Conflicts, Draft, bug, shop"),
        "{spoken}"
    );
    let spoken = label(&window.rt, &review_key(9)).unwrap();
    assert!(!spoken.contains("New"), "{spoken}");
    let told = told(&window.rt, &review_key(12)).unwrap();
    assert!(
        format!("{told:?}").contains("feature-12 into main"),
        "{told:?}"
    );
    assert_eq!(window.status(), "Merge requests: 2");
    assert_eq!(
        label(&window.rt, ACCOUNT).unwrap(),
        "Анна Иванова on localhost:8080"
    );
    click(&mut window.rt, ACCOUNT);
    assert_eq!(window.host.take_ran(), [ACCOUNTS]);
    // The commands are about the selected row, and it is not new once it was opened.
    let selected = window.source.state.selected().unwrap();
    assert_eq!((selected.number, selected.updated), (12, 1_700_000_000));
    window.source.state.opened(12);
    settle(&mut window.rt, 3);
    let spoken = label(&window.rt, &review_key(12)).unwrap();
    assert!(!spoken.contains("New"), "{spoken}");
}

/// GT-182: the keys and the mouse select a row; Enter, a double click and the menu are about it.
#[test]
fn g27_gt182_the_selected_merge_request_is_the_one_of_the_commands() {
    let reviews = (1..=3).map(|number| review(number, "Title")).collect();
    let mut window = opened(logged_in(), vec![page(reviews)]);
    let selected = |window: &Opened| window.source.state.selected().unwrap().number;
    focus(&mut window.rt, LIST);
    assert!(is_selected(&window.rt, &review_key(1)));
    press(&mut window.rt, Key::Down);
    assert!(is_selected(&window.rt, &review_key(2)));
    assert_eq!(selected(&window), 2);
    press(&mut window.rt, Key::End);
    assert_eq!(selected(&window), 3);
    press(&mut window.rt, Key::Down);
    assert_eq!(selected(&window), 3, "the last one");
    press(&mut window.rt, Key::Enter);
    assert_eq!(window.host.take_ran(), [BROWSE]);
    click(&mut window.rt, &review_key(1));
    assert_eq!(selected(&window), 1);
    assert!(element(&window.rt, LIST).focused);
    assert!(window.host.take_ran().is_empty());
    double_click(&mut window.rt, &review_key(2));
    assert_eq!(window.host.take_ran(), [BROWSE]);
    right_click(&mut window.rt, &review_key(3));
    assert_eq!(selected(&window), 3);
    assert_eq!(
        window.host.take_menu(),
        [(BROWSE.to_owned(), true), (COPY_ADDRESS.to_owned(), true)]
    );
}

/// GT-182: Enter in the search and the quick filters read the list again; the buttons say what is filtered.
#[test]
fn g27_gt182_the_filters_of_the_list() {
    let mut window = opened(logged_in(), vec![page(vec![review(1, "One")])]);
    assert_eq!(window.asked(), [(Filter::default(), 1)]);
    assert!(found(&window.rt, CLEAR_FILTERS).is_none());
    assert!(found(&window.rt, &reset_key(By::State)).is_none());

    run(&mut window.rt, FOCUS_SEARCH);
    assert!(element(&window.rt, SEARCH).focused);
    window.type_text("card");
    assert!(
        window.asked().is_empty(),
        "nothing is asked while they type"
    );
    press(&mut window.rt, Key::Enter);
    let mut filter = Filter {
        text: "card".into(),
        ..Filter::default()
    };
    assert_eq!(window.asked(), [(filter.clone(), 1)]);
    press(&mut window.rt, Key::Enter);
    assert!(window.asked().is_empty(), "the same words");
    press(&mut window.rt, Key::Down);
    assert!(element(&window.rt, LIST).focused);

    // A quick filter is a command, which changes the state as the plugin does.
    let of_mine = |mine| of_mine(mine).0;
    click(&mut window.rt, &mine_key(Mine::ToReview));
    assert_eq!(window.host.take_ran(), [of_mine(Mine::ToReview)]);
    window.source.state.toggle(Mine::ToReview);
    window.source.state.set_filter(|filter| {
        filter.author = Some("petrov".into());
        filter.stage = None;
    });
    settle(&mut window.rt, 3);
    filter.mine = Some(Mine::ToReview);
    (filter.author, filter.stage) = (Some("petrov".into()), None);
    assert_eq!(window.asked(), [(filter.clone(), 1)]);
    let is_on = |window: &Opened, mine| is_checked(&window.rt, &mine_key(mine)).unwrap();
    assert_eq!(is_on(&window, Mine::ToReview), "checked");
    assert_eq!(is_on(&window, Mine::Own), "unchecked");
    let of = |window: &Opened, by| label(&window.rt, &filter_key(by)).unwrap();
    assert_eq!(of(&window, By::Author), "Author: petrov");
    assert_eq!(of(&window, By::State), "State: Any State");
    assert_eq!(of(&window, By::Label), "Label");
    click(&mut window.rt, &filter_key(By::Label));
    assert_eq!(window.host.take_ran(), [By::Label.choose()]);

    click(&mut window.rt, &reset_key(By::Author));
    filter.author = None;
    click(&mut window.rt, &reset_key(By::State));
    let without_the_author = filter.clone();
    filter.stage = Some(Stage::Open);
    assert_eq!(
        window.asked(),
        [(without_the_author, 1), (filter.clone(), 1)]
    );
    click(&mut window.rt, CLEAR_FILTERS);
    assert_eq!(window.host.take_ran(), [CLEAR]);
    window
        .source
        .state
        .set_filter(|filter| *filter = Filter::default());
    settle(&mut window.rt, 3);
    assert_eq!(element(&window.rt, SEARCH).text.unwrap_or_default(), "");
    assert!(found(&window.rt, CLEAR_FILTERS).is_none());
}

/// GT-182: the next page comes when the end of the list is near, once, without what is there already.
#[test]
fn g27_gt182_the_next_page_comes_at_the_end_of_the_list() {
    let of = |numbers: std::ops::RangeInclusive<u64>, next| Page {
        reviews: numbers.map(|number| review(number, "Title")).collect(),
        next,
    };
    let mut window = opened(logged_in(), vec![of(1..=40, Some(2)), of(40..=45, None)]);
    let pages = |window: &Opened| -> Vec<u32> {
        let asked = window.asked().into_iter();
        asked.map(|(_, page)| page).collect()
    };
    assert_eq!(pages(&window), [1], "the end is far");
    assert_eq!(window.status(), "Merge requests: 40+");
    focus(&mut window.rt, LIST);
    press(&mut window.rt, Key::End);
    settle(&mut window.rt, 4);
    assert_eq!(pages(&window), [2]);
    assert_eq!(window.status(), "Merge requests: 45");
    assert!(is_selected(&window.rt, &review_key(40)), "the row stays");
    press(&mut window.rt, Key::End);
    settle(&mut window.rt, 4);
    assert!(is_selected(&window.rt, &review_key(45)));
    assert!(pages(&window).is_empty(), "there are no more");
}

/// What the list says without rows, and what stays when Refresh gets no answer.
#[test]
fn g27_what_stands_in_the_place_of_the_list() {
    let mut window = opened(logged_in(), vec![Page::default()]);
    assert_eq!(window.status(), "No open merge requests");
    window.source.state.toggle(Mine::Own);
    settle(&mut window.rt, 3);
    assert_eq!(window.status(), "No merge requests match the filters");

    let trouble = Trouble::NoConnection("Connection refused".into());
    *window.source.trouble.lock().unwrap() = Some(trouble);
    window.source.state.reload();
    settle(&mut window.rt, 3);
    let refused = "The server does not answer: Connection refused";
    assert_eq!(window.status(), refused);

    *window.source.trouble.lock().unwrap() = None;
    *window.source.pages.lock().unwrap() = vec![page(vec![review(1, "One")])];
    window.source.is_held.store(true, Ordering::SeqCst);
    window.source.state.reload();
    settle(&mut window.rt, 3);
    window.source.gate.repository_changed();
    settle(&mut window.rt, 3);
    assert_eq!(window.rows().len(), 1);

    let trouble = Trouble::NoConnection("Connection refused".into());
    *window.source.trouble.lock().unwrap() = Some(trouble);
    window.source.state.reload();
    settle(&mut window.rt, 3);
    assert_eq!(window.status(), "Loading…");
    assert_eq!(window.rows().len(), 1, "the old ones stay while it reads");
    window.source.gate.repository_changed();
    settle(&mut window.rt, 3);
    assert_eq!((window.rows().len(), window.status()), (1, refused.into()));

    let places = [
        (
            Place::NoRepository,
            "The project is not in a Git repository",
        ),
        (
            Place::NoHosting,
            "The repository has no remote on a server with merge requests",
        ),
        (
            Place::Another("bitbucket.org".into()),
            "Merge requests are shown for GitLab and GitHub. The remote is on bitbucket.org",
        ),
    ];
    for (place, words) in places {
        *window.source.place.lock().unwrap() = Ok(place);
        window.source.state.place_changed();
        settle(&mut window.rt, 3);
        assert_eq!(window.status(), words);
        assert!(window.source.state.selected().is_none());
    }
}

/// GT-181: the login takes the address of the project and a token, which nobody sees; a refusal is said and the token
/// stays to be corrected; after a login the field is empty.
#[test]
fn g27_gt181_the_login() {
    let mut window = opened(logged_out(), vec![page(vec![review(1, "One")])]);
    assert!(window.asked().is_empty(), "nothing before the login");
    assert_eq!(element(&window.rt, SERVER).text.unwrap(), ADDRESS);
    assert!(window.told().contains("The address begins with http:"));
    assert!(found(&window.rt, BACK).is_none(), "there is no list yet");
    click(&mut window.rt, MAKE_A_TOKEN);
    assert_eq!(window.host.take_ran(), [MAKE_TOKEN]);

    // Without a token there is nothing to send.
    click(&mut window.rt, LOG_IN);
    assert!(window.tokens().is_empty());
    assert!(element(&window.rt, TOKEN).focused);
    *window.source.login.lock().unwrap() = Err(Trouble::WrongToken);
    window.type_text("glpat-xyz");
    let shown = element(&window.rt, TOKEN).text.unwrap_or_default();
    assert!(!shown.contains("glpat") && !window.told().contains("glpat"));
    press(&mut window.rt, Key::Enter);
    settle(&mut window.rt, 3);
    let sent = (ADDRESS.to_owned(), "glpat-xyz".to_owned());
    assert_eq!(window.tokens(), [sent.clone()]);
    let refusal = label(&window.rt, REFUSAL).unwrap();
    assert!(refusal.starts_with("The server does not accept the token."));

    *window.source.login.lock().unwrap() = Ok(());
    click(&mut window.rt, LOG_IN);
    settle(&mut window.rt, 4);
    assert_eq!(window.tokens(), [sent]);
    assert_eq!(window.rows().len(), 1);
    // Another account: the fields are empty again, and there is a way back.
    window.source.state.ask_to_log_in();
    settle(&mut window.rt, 3);
    assert!(element(&window.rt, TOKEN).focused);
    press(&mut window.rt, Key::Enter);
    assert!(window.tokens().is_empty(), "the old token is gone");
    press(&mut window.rt, Key::Escape);
    assert_eq!(window.rows().len(), 1);
    assert!(element(&window.rt, LIST).focused);
}

/// GT-181: a token that the server does not take any more leads to the login.
#[test]
fn g27_gt181_a_token_that_expired_asks_for_a_new_one() {
    let mut window = opened(logged_in(), vec![page(vec![review(1, "One")])]);
    *window.source.trouble.lock().unwrap() = Some(Trouble::WrongToken);
    window.source.state.reload();
    settle(&mut window.rt, 3);
    let refusal = label(&window.rt, REFUSAL).unwrap();
    assert!(refusal.starts_with("The server does not accept the token."));
    assert!(found(&window.rt, BACK).is_none());
    assert!(!is_off(&window.rt, LOG_IN));
    focus(&mut window.rt, TOKEN);
    window.type_text("new");
    press(&mut window.rt, Key::Enter);
    settle(&mut window.rt, 4);
    assert_eq!(window.rows().len(), 1);
}

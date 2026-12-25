//! The login to Jira with a source of the test instead of a server (G55).

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use super::{
    super::testing::{click, element, found, label, press, settle, stage_of},
    *,
};
use crate::jira::Account;

#[derive(Default)]
struct FakeJira {
    account: Option<Account>,
    asked: Mutex<Vec<[String; 3]>>,
    refusal: Mutex<Option<Trouble>>,
    left: AtomicUsize,
}

impl JiraSource for FakeJira {
    fn account(&self) -> Option<Account> {
        self.account.clone()
    }

    fn log_in(
        &self,
        address: String,
        login: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        self.asked.lock().unwrap().push([address, login, token]);
        let answer = self.refusal.lock().unwrap().take().map_or(Ok(()), Err);
        Box::pin(async move { answer })
    }

    fn leave(&self) {
        self.left.fetch_add(1, Ordering::SeqCst);
    }
}

/// GT-202: the token is asked for with the address and the mail; a refusal is said, a login closes the tab.
#[test]
fn g55_gt202_the_login_to_jira() {
    let source = Arc::new(FakeJira::default());
    *source.refusal.lock().unwrap() = Some(Trouble::WrongToken);
    let view = Rc::new(JiraLogin::new(source.clone()));
    let (mut rt, _host) = stage_of(view, (500., 600.), false);
    settle(&mut rt, 3);
    let mut write = |rt: &mut rune::Runtime<_>, text: &str| {
        for sign in text.chars() {
            press(rt, Key::Text(sign.to_string()));
        }
        press(rt, Key::Enter);
    };
    assert!(element(&rt, SERVER).focused);
    write(&mut rt, "http://localhost");
    let told = format!("{:?}", rt.accessibility_json());
    assert!(told.contains("The address begins with http:"));
    write(&mut rt, "a@b.example");
    click(&mut rt, LOG_IN);
    assert!(source.asked.lock().unwrap().is_empty(), "without a token");
    assert!(element(&rt, TOKEN).focused);
    write(&mut rt, "secret");
    settle(&mut rt, 3);
    let asked = ["http://localhost", "a@b.example", "secret"].map(str::to_owned);
    assert_eq!(*source.asked.lock().unwrap(), std::slice::from_ref(&asked));
    let refusal = label(&rt, REFUSAL).unwrap();
    assert!(refusal.starts_with("The server does not accept the token."));
    assert_eq!(source.left.load(Ordering::SeqCst), 0);
    let told = format!("{:?}", rt.accessibility_json());
    assert!(!told.contains("secret"), "the token is not shown");

    click(&mut rt, LOG_IN);
    settle(&mut rt, 3);
    assert_eq!(source.asked.lock().unwrap().len(), 2);
    assert_eq!(source.left.load(Ordering::SeqCst), 1);
    assert!(found(&rt, REFUSAL).is_none());
}

/// Who was logged in sees their server and gives a new token only.
#[test]
fn g55_gt202_a_login_again_asks_for_the_token_only() {
    let account = Account {
        address: "https://jira.example.com".into(),
        login: "a@b.example".into(),
        name: "Anna".into(),
    };
    let source = Arc::new(FakeJira {
        account: Some(account),
        ..FakeJira::default()
    });
    let view = Rc::new(JiraLogin::new(source));
    let (mut rt, _host) = stage_of(view, (500., 600.), false);
    settle(&mut rt, 3);
    assert!(element(&rt, TOKEN).focused);
    let text = |key| element(&rt, key).text.unwrap_or_default();
    assert_eq!(text(SERVER), "https://jira.example.com");
    assert_eq!(text(MAIL), "a@b.example");
}

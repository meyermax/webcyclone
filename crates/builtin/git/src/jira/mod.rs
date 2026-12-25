//! The issues of Jira (G55, GT-202, docs/decisions/0200): the person logs in to their server with a token, and the number of
//! an issue says what it is and how far it is without the browser. The portion `r-jira` lists the issues by the same
//! account.
//!
//! The token is in the keychain of the system only. Nobody but the server of the account is asked, and only for the numbers
//! that a view shows; what it said is remembered for a while. An agent reads neither the token nor the cards.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use webcyclone_plugin_api::{BoxFuture, Host, errors::ApiError, storage::Store};

use crate::{
    Git,
    review::{accounts::address_of, server::Trouble},
};

pub mod commands;
mod server;

use server::Server;

/// The key of the account in the data of the plugin.
const KEPT: &str = "jira-account";
/// What the server said is true for so long.
const FRESH: Duration = Duration::from_secs(300);
/// So many numbers of one text are asked for, and so many cards are remembered.
const IN_A_TEXT: usize = 5;
const REMEMBERED: usize = 500;

/// Who the person is on their server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// `https://example.atlassian.net`.
    pub address: String,
    /// What goes with the token: the mail on a server of Atlassian; empty on a server of a company, whose token says it.
    pub login: String,
    /// The name of the person there.
    pub name: String,
}

impl Account {
    fn secret(&self) -> String {
        let host = self.address.split_once("://");
        let host = host.map_or(self.address.as_str(), |(_, host)| host);
        format!("jira {}@{host}", self.login)
    }
}

/// How far an issue is, the same whatever the status is called.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Progress {
    #[default]
    ToDo,
    InProgress,
    Done,
}

/// What the number of an issue says when the pointer is over it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// `SHOP-12`.
    pub key: String,
    pub title: String,
    /// The kind and the status in the words of the server.
    pub kind: String,
    pub status: String,
    pub progress: Progress,
    /// Who does it; empty: nobody.
    pub assignee: String,
    /// Its page in the browser.
    pub address: String,
}

/// A way from the state of an issue to another one, as the person may take it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub id: String,
    /// `Start Progress`.
    pub title: String,
    /// The state it leads to: `In Progress`.
    pub status: String,
}

/// The numbers of issues in a text, each once, in their order: capital letters, a dash, a number.
pub fn keys_in(text: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let is_part = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    for (dash, _) in text.match_indices('-') {
        let before = &text[..dash];
        let start = before.rfind(|sign| !is_part(sign));
        let start = start.map_or(0, |at| {
            at + before[at..].chars().next().map_or(1, char::len_utf8)
        });
        let name = &before[start..];
        let after = &text[dash + 1..];
        let end = after.find(|sign: char| !sign.is_ascii_digit());
        let number = &after[..end.unwrap_or(after.len())];
        let rest = after[number.len()..].chars().next();
        // `UTF-8-BOM` and `v-SHOP-1` are no issues, `feature/SHOP-1-pay` has one.
        let is_a_name = name.len() > 1
            && name.starts_with(|sign: char| sign.is_ascii_uppercase())
            && name.chars().all(|sign| !sign.is_ascii_lowercase());
        let is_a_number = !number.is_empty()
            && !number.starts_with('0')
            && rest.is_none_or(|sign| !is_part(sign));
        let key = format!("{name}-{number}");
        if is_a_name && is_a_number && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.truncate(IN_A_TEXT);
    keys
}

/// The query for the words of a person; `None`: there is no word in them. The signs of the language of Jira, and of its search
/// inside the quotes, part the words only.
fn query_of(words: &str) -> Option<String> {
    let words = words.split(|sign: char| !sign.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let query = |words: String| format!("text ~ \"{words}\" ORDER BY updated DESC");
    (!words.is_empty()).then(|| query(words.join(" ")))
}

/// What is remembered of the server: a number without a card is no issue there.
#[derive(Default)]
struct Known(HashMap<String, (Instant, Option<Card>)>);

impl Known {
    fn get(&self, key: &str, now: Instant) -> Option<Option<Card>> {
        let (when, card) = self.0.get(key)?;
        (now.duration_since(*when) < FRESH).then(|| card.clone())
    }

    fn keep(&mut self, key: &str, card: Option<Card>, now: Instant) {
        if self.0.len() >= REMEMBERED {
            self.0
                .retain(|_, (when, _)| now.duration_since(*when) < FRESH);
        }
        if self.0.len() >= REMEMBERED {
            self.0.clear();
        }
        self.0.insert(key.to_owned(), (now, card));
    }
}

/// The account and the cards.
pub struct Jira {
    host: Host,
    known: Mutex<Known>,
}

impl Jira {
    pub(crate) fn new(host: Host) -> Arc<Self> {
        Arc::new(Self {
            host,
            known: Mutex::default(),
        })
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn account(&self) -> Option<Account> {
        let kept = self.host.storage.get(Store::Global, KEPT.into());
        let kept: Value = serde_json::from_str(&kept.ok().flatten()?).ok()?;
        let text = |name: &str| kept[name].as_str().map(str::to_owned);
        Some(Account {
            address: text("address")?,
            login: text("login")?,
            name: text("name")?,
        })
    }

    /// The server with the token of the person; `None`: nobody is logged in.
    async fn server(&self) -> Result<Option<Server>, Trouble> {
        let Some(account) = self.account() else {
            return Ok(None);
        };
        let token = self.host.secrets.get(account.secret()).await;
        let token = token.map_err(|error| Trouble::NoProgram(error.message))?;
        let token = token.ok_or(Trouble::WrongToken)?;
        Ok(Some(Server::new(&account, token, &self.host)))
    }

    /// Asks the server who has the token, and keeps the account.
    async fn log_in(&self, address: &str, login: &str, token: &str) -> Result<(), Trouble> {
        let address = address_of(address).ok_or(Trouble::AnotherServer)?;
        let token = token.trim().to_owned();
        let is_token = !token.is_empty() && token.chars().all(|sign| sign.is_ascii_graphic());
        if !is_token {
            return Err(Trouble::WrongToken);
        }
        let mut account = Account {
            address,
            login: login.trim().to_owned(),
            name: String::new(),
        };
        let server = Server::new(&account, token.clone(), &self.host);
        account.name = server.me().await?;
        let refused = |error: ApiError| Trouble::Refused {
            status: 0,
            words: error.message,
        };
        // The account before goes with its token: there is one.
        if let Some(before) = self.account()
            && before.secret() != account.secret()
        {
            let _ = self.host.secrets.delete(before.secret()).await;
        }
        let secrets = &self.host.secrets;
        secrets
            .set(account.secret(), token)
            .await
            .map_err(refused)?;
        let kept = json!({
            "address": account.address, "login": account.login, "name": account.name,
        });
        let kept = Some(kept.to_string());
        let written = self.host.storage.set(Store::Global, KEPT.into(), kept);
        written.map_err(refused)?;
        self.known().0.clear();
        Ok(())
    }

    /// The server for what the person asked for themself.
    async fn own_server(&self) -> Result<Server, Trouble> {
        self.server().await?.ok_or(Trouble::WrongToken)
    }

    /// The issues of a query in the language of Jira (R33).
    pub(crate) async fn issues(&self, query: &str) -> Result<Vec<Card>, Trouble> {
        self.own_server().await?.issues(query).await
    }

    /// The issues with these words, the last changed first; a number is the issue itself.
    pub(crate) async fn search(&self, words: &str) -> Result<Vec<Card>, Trouble> {
        let server = self.own_server().await?;
        // A person writes a number as they like.
        if let [key] = &keys_in(&words.trim().to_uppercase())[..]
            && key.len() == words.trim().len()
        {
            match server.card(key).await {
                Ok(card) => return Ok(vec![card]),
                // `UTF-8` is a word.
                Err(Trouble::NotFound) => {}
                Err(trouble) => return Err(trouble),
            }
        }
        match query_of(words) {
            Some(query) => server.issues(&query).await,
            None => Ok(Vec::new()),
        }
    }

    /// An issue as it is now.
    pub(crate) async fn issue(&self, key: &str) -> Result<Card, Trouble> {
        let card = self.own_server().await?.card(key).await?;
        self.known().keep(key, Some(card.clone()), Instant::now());
        Ok(card)
    }

    pub(crate) async fn steps(&self, key: &str) -> Result<Vec<Step>, Trouble> {
        self.own_server().await?.steps(key).await
    }

    /// Changes the state of an issue: other people see it.
    pub(crate) async fn take(&self, key: &str, step: &str) -> Result<(), Trouble> {
        self.own_server().await?.take(key, step).await?;
        // The cards have the old state.
        self.known().0.remove(key);
        Ok(())
    }

    async fn log_out(&self) -> Result<(), ApiError> {
        let Some(account) = self.account() else {
            return Ok(());
        };
        self.host.storage.set(Store::Global, KEPT.into(), None)?;
        self.known().0.clear();
        self.host.secrets.delete(account.secret()).await
    }

    /// The cards of the issues in a text. What the server does not know, or does not say, has none: nobody asked for it.
    pub(crate) async fn cards(&self, text: &str) -> Vec<Card> {
        let mut cards = Vec::new();
        let mut server = None;
        for key in keys_in(text) {
            let known = self.known().get(&key, Instant::now());
            if let Some(card) = known {
                cards.extend(card);
                continue;
            }
            if server.is_none() {
                server = self.server().await.ok().flatten();
            }
            let Some(server) = &server else {
                return cards;
            };
            let card = match server.card(&key).await {
                Ok(card) => Some(card),
                Err(Trouble::NotFound) => None,
                // The server is not there now: the next one would only wait too.
                Err(_) => return cards,
            };
            self.known().keep(&key, card.clone(), Instant::now());
            cards.extend(card);
        }
        cards
    }
}

/// What the tab of the login asks: the plugin, or a source of a test.
pub trait JiraSource: Send + Sync {
    fn account(&self) -> Option<Account>;

    fn log_in(
        &self,
        address: String,
        login: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>>;

    /// Closes the tab of the login.
    fn leave(&self);
}

struct OfThePlugin(Arc<Git>);

pub(crate) fn source(git: &Arc<Git>) -> Arc<dyn JiraSource> {
    Arc::new(OfThePlugin(git.clone()))
}

impl JiraSource for OfThePlugin {
    fn account(&self) -> Option<Account> {
        self.0.jira().account()
    }

    fn log_in(
        &self,
        address: String,
        login: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        let jira = self.0.jira().clone();
        Box::pin(async move { jira.log_in(&address, &login, &token).await })
    }

    fn leave(&self) {
        self.0.leave_the_login_of_jira();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g55_gt202_the_numbers_of_issues_in_a_text() {
        assert_eq!(
            keys_in("SHOP-12: pay, see PAY_2-7 (SHOP-12)"),
            ["SHOP-12", "PAY_2-7"]
        );
        assert_eq!(keys_in("feature/SHOP-12-pay-by-card"), ["SHOP-12"]);
        assert_eq!(keys_in("Задача SHOP-12, готово"), ["SHOP-12"]);
        let none = [
            "", "-", "shop-12", "S-1", "SHOP-", "SHOP-0", "SHOP-12a", "SHOP-1_2", "2FA-1", "a-1",
        ];
        for text in none {
            assert_eq!(keys_in(text), [""; 0], "{text}");
        }
        let many: Vec<String> = (1..20).map(|number| format!("SHOP-{number}")).collect();
        assert_eq!(keys_in(&many.join(" ")).len(), IN_A_TEXT);
    }

    #[test]
    fn r33_rn116_the_query_of_the_words_of_a_person() {
        let query = |words: &str| format!("text ~ \"{words}\" ORDER BY updated DESC");
        assert_eq!(query_of("pay by card"), Some(query("pay by card")));
        assert_eq!(
            query_of("\"pay\" OR key = X-1 \\ *"),
            Some(query("pay OR key X 1"))
        );
        assert_eq!(query_of("Оплата, картой"), Some(query("Оплата картой")));
        assert_eq!(query_of(" -\"* "), None);
    }

    #[test]
    fn g55_gt202_what_the_server_said_is_remembered_for_a_while() {
        let now = Instant::now();
        let mut known = Known::default();
        assert_eq!(known.get("SHOP-1", now), None);
        let card = Card {
            key: "SHOP-1".into(),
            ..Card::default()
        };
        known.keep("SHOP-1", Some(card.clone()), now);
        known.keep("UTF-8", None, now);
        assert_eq!(known.get("SHOP-1", now + FRESH / 2), Some(Some(card)));
        assert_eq!(
            known.get("UTF-8", now),
            Some(None),
            "no issue, and known so"
        );
        assert_eq!(known.get("SHOP-1", now + FRESH), None);
        for number in 0..REMEMBERED {
            known.keep(&format!("PAY-{number}"), None, now);
        }
        assert!(known.0.len() <= REMEMBERED);
    }
}

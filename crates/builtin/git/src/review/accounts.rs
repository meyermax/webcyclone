//! Who the person is on the servers of the hostings (G27, GT-181, docs/decisions/0200). The accounts are kept in the data of
//! the plugin, the same in every project; the token of each is in the keychain of the system and nowhere else.
//!
//! The address of a server comes from the remote of the project or from the person, never from the code.

use std::sync::Arc;

use serde_json::{Value, json};
use webcyclone_plugin_api::{
    Host,
    errors::ApiError,
    hosting::{Hosting, Kind},
    processes::Processes,
    secrets::Secrets,
    storage::{Storage, Store},
};

use super::{
    model::Person,
    server::{Server, Token},
};

/// The key of the accounts in the data of the plugin.
const KEPT: &str = "review-accounts";

/// The person on a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub kind: Kind,
    /// `https://gitlab.example.com`.
    pub address: String,
    pub person: Person,
}

impl Account {
    /// The name of its token in the keychain: what Keychain Access shows beside "WebCyclone plugin git".
    fn secret(&self) -> String {
        let host = after_the_scheme(&self.address);
        format!("review {}@{host}", self.person.login)
    }

    fn is_the_same(&self, other: &Self) -> bool {
        self.address == other.address && self.person.login == other.person.login
    }

    /// The project of a page of a remote on the server: `group/team/shop`. The remote may name the server otherwise — over
    /// ssh, with another port —: then the host says that it is the one.
    pub fn project(&self, page: &str) -> Option<String> {
        let under = |address: &str| {
            let project = page.strip_prefix(address)?.strip_prefix('/')?;
            Some(project.to_owned())
        };
        under(&self.address).or_else(|| {
            let (host, project) = after_the_scheme(page).split_once('/')?;
            (name_of(host) == name_of(after_the_scheme(&self.address))).then(|| project.to_owned())
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.name(), "address": self.address,
            "id": self.person.id, "login": self.person.login, "name": self.person.name,
        })
    }

    fn of_json(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().map(str::to_owned);
        Some(Self {
            kind: [Kind::GitLab, Kind::GitHub]
                .into_iter()
                .find(|kind| Some(kind.name()) == value["kind"].as_str())?,
            address: text("address")?,
            person: Person {
                id: value["id"].as_u64()?,
                login: text("login")?,
                name: text("name")?,
            },
        })
    }
}

fn after_the_scheme(address: &str) -> &str {
    address.split_once("://").map_or(address, |(_, rest)| rest)
}

/// The name of a host without its port and its path.
fn name_of(host: &str) -> &str {
    let end = host.find(['/', ':']).unwrap_or(host.len());
    &host[..end]
}

/// The address of a server as the person wrote it: `gitlab.example.com`, `https://gitlab.example.com/`. `None`: it is none.
pub fn address_of(written: &str) -> Option<String> {
    let written = written.trim();
    let (scheme, rest) = match written.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => ("https".to_owned(), written),
    };
    let rest = rest.split(['?', '#']).next()?.trim_end_matches('/');
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (rest, String::new()),
    };
    let is_good =
        |character: char| character.is_ascii_alphanumeric() || "-._:/~[]".contains(character);
    let is_an_address = matches!(scheme.as_str(), "https" | "http")
        && !name_of(host).is_empty()
        && rest.chars().all(is_good);
    is_an_address.then(|| format!("{scheme}://{}{path}", host.to_ascii_lowercase()))
}

/// The address of the server of a page of a project: its scheme and its host.
pub fn server_of(page: &str) -> String {
    let (scheme, rest) = page.split_once("://").unwrap_or(("https", page));
    let host = rest.split('/').next().unwrap_or_default();
    format!("{scheme}://{host}")
}

/// The page where the person makes a token, with its name and what it may do already filled in.
pub fn page_of_tokens(kind: Kind, address: &str) -> String {
    match kind {
        Kind::GitLab => {
            format!("{address}/-/user_settings/personal_access_tokens?name=WebCyclone&scopes=api")
        }
        Kind::GitHub => {
            format!("{address}/settings/tokens/new?description=WebCyclone&scopes=repo,read:org")
        }
    }
}

/// The accounts of the person.
#[derive(Clone)]
pub struct Accounts {
    storage: Arc<dyn Storage>,
    secrets: Arc<dyn Secrets>,
    processes: Arc<dyn Processes>,
}

impl Accounts {
    pub fn new(host: Host) -> Self {
        Self::with(host.storage, host.secrets, host.processes)
    }

    /// The same without a project: the window Clone Repository has none (G50).
    pub fn with(
        storage: Arc<dyn Storage>,
        secrets: Arc<dyn Secrets>,
        processes: Arc<dyn Processes>,
    ) -> Self {
        Self {
            storage,
            secrets,
            processes,
        }
    }

    pub fn all(&self) -> Vec<Account> {
        let kept = self.storage.get(Store::Global, KEPT.into());
        let kept = kept.ok().flatten().unwrap_or_default();
        let kept: Value = serde_json::from_str(&kept).unwrap_or_default();
        let kept = kept.as_array().into_iter().flatten();
        kept.filter_map(Account::of_json).collect()
    }

    /// The account for a remote, and its project on the server. The last one the person logged in to comes first.
    pub fn of_remote(&self, remote: &Hosting) -> Option<(Account, String)> {
        let all = self.all().into_iter();
        let mut found = all.filter_map(|account| {
            let project = account.project(&remote.page)?;
            Some((account, project))
        });
        found.next()
    }

    /// The server as the account knows it; `None`: its token is not in the keychain any more.
    pub async fn server(&self, account: &Account) -> Result<Option<Server>, ApiError> {
        let token = self.secrets.get(account.secret()).await?;
        let token = token.and_then(|token| Token::new(&token));
        Ok(token.map(|token| {
            let server = self.server_with(account.kind, &account.address, token);
            server.of(account.person.clone())
        }))
    }

    /// The server with a token that is not kept yet.
    pub fn server_with(&self, kind: Kind, address: &str, token: Token) -> Server {
        Server::new(kind, address, token, self.processes.clone())
    }

    /// Keeps an account and its token: the token first, so that no account is without one.
    pub async fn keep(&self, account: Account, token: &Token) -> Result<(), ApiError> {
        let secret = token.secret().to_owned();
        self.secrets.set(account.secret(), secret).await?;
        let mut all = self.all();
        all.retain(|one| !one.is_the_same(&account));
        all.insert(0, account);
        self.write(&all)
    }

    /// The account that is used on its server from now on.
    pub fn make_first(&self, address: &str, login: &str) -> Result<(), ApiError> {
        let mut all = self.all();
        let mut accounts = all.iter();
        let at = accounts.position(|one| one.address == address && one.person.login == login);
        if let Some(at) = at {
            all[..=at].rotate_right(1);
            self.write(&all)?;
        }
        Ok(())
    }

    /// Forgets an account and takes its token out of the keychain.
    pub async fn forget(&self, account: &Account) -> Result<(), ApiError> {
        let mut all = self.all();
        all.retain(|one| !one.is_the_same(account));
        self.write(&all)?;
        self.secrets.delete(account.secret()).await
    }

    fn write(&self, all: &[Account]) -> Result<(), ApiError> {
        let all: Vec<Value> = all.iter().map(Account::to_json).collect();
        let kept = (!all.is_empty()).then(|| Value::Array(all).to_string());
        self.storage.set(Store::Global, KEPT.into(), kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(address: &str) -> Account {
        Account {
            kind: Kind::GitLab,
            address: address.into(),
            person: Person {
                id: 7,
                login: "ivanova".into(),
                name: "M. Ivanova".into(),
            },
        }
    }

    #[test]
    fn g27_gt181_the_address_of_a_server_as_it_is_written() {
        for (written, expected) in [
            ("gitlab.example.com", Some("https://gitlab.example.com")),
            (
                " HTTPS://GitLab.example.com/ ",
                Some("https://gitlab.example.com"),
            ),
            (
                "http://localhost:8080/gitlab/",
                Some("http://localhost:8080/gitlab"),
            ),
            ("https://a.example/b?c=d#e", Some("https://a.example/b")),
            ("ssh://a.example", None),
            ("a b", None),
            ("https://", None),
            ("https://name:word@a.example", None),
            ("", None),
        ] {
            assert_eq!(address_of(written).as_deref(), expected, "{written}");
        }
        let page = "https://gitlab.example.com:8443/a/b";
        assert_eq!(server_of(page), "https://gitlab.example.com:8443");
    }

    /// The remote and the account may name the server in other words.
    #[test]
    fn g27_gt181_the_project_of_a_remote() {
        let of = |address: &str, remote: &str| {
            let remote = Hosting::guessed(remote).unwrap();
            account(address).project(&remote.page)
        };
        let shop = Some("group/team/shop".to_owned());
        let plain = "https://git.example.com";
        assert_eq!(
            of(plain, "https://git.example.com/group/team/shop.git"),
            shop
        );
        assert_eq!(of(plain, "git@git.example.com:group/team/shop.git"), shop);
        assert_eq!(
            of(
                "https://git.example.com:8443",
                "ssh://git@git.example.com:22/group/team/shop"
            ),
            shop
        );
        assert_eq!(
            of(
                "https://git.example.com/lab",
                "https://git.example.com/lab/group/team/shop"
            ),
            shop
        );
        assert_eq!(
            of(
                plain,
                "https://git.example.com.evil.example/group/team/shop"
            ),
            None
        );
        assert_eq!(of(plain, "git@other.example.com:group/team/shop"), None);
        // A host whose name only ends so is another one.
        let longer = "https://evil-git.example.com/group/team/shop";
        assert_eq!(of(plain, longer), None);
    }

    #[test]
    fn g27_gt181_an_account_is_kept_without_its_token() {
        let account = account("https://git.example.com");
        let kept = account.to_json();
        assert_eq!(Account::of_json(&kept), Some(account.clone()));
        assert_eq!(account.secret(), "review ivanova@git.example.com");
        let mut other = account.clone();
        other.person.name = "Anna Ivanova".into();
        assert!(account.is_the_same(&other), "the login says who it is");
        other.person.login = "petrov".into();
        assert!(!account.is_the_same(&other), "two people of one server");
        assert_eq!(Account::of_json(&json!({"kind": "Gitea"})), None);
    }
}

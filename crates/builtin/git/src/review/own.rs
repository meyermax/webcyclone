//! The repositories of the person on the servers they logged in to (G50, GT-170, docs/decisions/0199): what the window
//! Clone Repository offers beside its fields. The last ones that were worked on come first, as the servers have them.

use serde_json::Value;
use webcyclone_plugin_api::{hosting::Kind, texts::Message};

use super::{
    accounts::{Account, Accounts},
    http::Method,
    said,
    server::Trouble,
};

/// How many repositories a page of a server has, and how many pages are read at most: who has more types the address.
const PER_PAGE: u32 = 100;
const PAGES: u32 = 10;

/// A repository on a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// `group/team/shop`.
    pub name: String,
    /// The addresses for git: over HTTP and over ssh. A server may give only one of them.
    pub address: String,
    pub ssh: String,
}

/// What one account has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfAccount {
    pub login: String,
    /// `https://gitlab.example.com`.
    pub server: String,
    pub found: Result<Vec<Own>, Message>,
}

/// Asks the server of each account, one after another, and says what it has.
pub async fn all(accounts: &Accounts, mut say: impl FnMut(OfAccount)) {
    for account in accounts.all() {
        let found = of_account(accounts, &account).await;
        say(OfAccount {
            login: account.person.login,
            server: account.address,
            found: found.map_err(|trouble| said(&trouble)),
        });
    }
}

async fn of_account(accounts: &Accounts, account: &Account) -> Result<Vec<Own>, Trouble> {
    let server = match accounts.server(account).await {
        Ok(Some(server)) => server,
        Ok(None) => return Err(Trouble::WrongToken),
        // The keychain did not give the token: its words are for the person.
        Err(error) => return Err(Trouble::Forbidden(error.message)),
    };
    let mut found = Vec::new();
    let mut page = 1;
    for _ in 0..PAGES {
        let answer = server.ask(Method::Get, &path(server.kind, page), None);
        let answer = answer.await?;
        let all = answer.value.as_array().ok_or(Trouble::Unreadable)?;
        found.extend(all.iter().filter_map(own));
        match answer.next {
            Some(next) => page = next,
            None => break,
        }
    }
    Ok(found)
}

fn path(kind: Kind, page: u32) -> String {
    match kind {
        Kind::GitLab => format!(
            "projects?membership=true&archived=false&simple=true&order_by=last_activity_at&per_page={PER_PAGE}&page={page}"
        ),
        Kind::GitHub => format!("user/repos?sort=pushed&per_page={PER_PAGE}&page={page}"),
    }
}

/// A repository as GitLab or GitHub says it: the names of the fields tell them apart.
fn own(value: &Value) -> Option<Own> {
    let text = |names: [&str; 2]| {
        let mut texts = names.iter().filter_map(|name| value[*name].as_str());
        texts.next().map(str::to_owned)
    };
    let own = Own {
        name: text(["path_with_namespace", "full_name"])?,
        address: text(["http_url_to_repo", "clone_url"]).unwrap_or_default(),
        ssh: text(["ssh_url_to_repo", "ssh_url"]).unwrap_or_default(),
    };
    (!own.address.is_empty() || !own.ssh.is_empty()).then_some(own)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// G50, GT-170: what each server says of a repository, and one without an address is left out.
    #[test]
    fn g50_gt170_the_repositories_of_the_servers() {
        let gitlab = json!({
            "id": 7, "path_with_namespace": "group/team/shop",
            "http_url_to_repo": "https://gitlab.example.com/group/team/shop.git",
            "ssh_url_to_repo": "git@gitlab.example.com:group/team/shop.git",
        });
        let shop = own(&gitlab).unwrap();
        assert_eq!(shop.name, "group/team/shop");
        assert_eq!(
            shop.address,
            "https://gitlab.example.com/group/team/shop.git"
        );
        assert_eq!(shop.ssh, "git@gitlab.example.com:group/team/shop.git");
        let github = json!({
            "full_name": "anna/shop", "clone_url": "https://github.com/anna/shop.git",
            "ssh_url": "git@github.com:anna/shop.git",
        });
        assert_eq!(own(&github).unwrap().ssh, "git@github.com:anna/shop.git");
        let only_ssh = json!({"full_name": "a/b", "clone_url": null, "ssh_url": "git@h:a/b.git"});
        assert_eq!(own(&only_ssh).unwrap().address, "");
        assert_eq!(own(&json!({"full_name": "a/b"})), None);
        assert!(path(Kind::GitLab, 2).ends_with("&page=2"));
        assert!(path(Kind::GitHub, 1).starts_with("user/repos?sort=pushed"));
    }
}

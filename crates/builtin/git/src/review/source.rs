//! The window Merge Requests as the plugin reads it: the remote on the thread `git.read`, the server through `curl`, whose
//! output comes on the threads of the core (AR-4).

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture,
    hosting::{Hosting, Kind},
};

use super::{
    Place, Project, ReviewSource, ReviewState,
    accounts::{self, Account},
    gitlab,
    model::{Filter, Page},
    server::{Server, Token, Trouble},
};
use crate::{Git, hosting::remote_of, worker};

/// The source of the window of the plugin.
pub(crate) struct GitReviews(pub(crate) Arc<Git>);

impl Git {
    /// Where the reviews of the project are, by its remote and the accounts of the person.
    pub(crate) async fn place_of_the_reviews(&self) -> Result<Place, String> {
        let Some((opened, _)) = self.known_repository().await else {
            return Ok(Place::NoRepository);
        };
        let read = self
            .read
            .run(move |_| remote_of(&opened.repository.to_thread_local()));
        let remote = match read.await {
            Ok(remote) => remote,
            Err(worker::Gone) => return Err("reading the remotes panicked".into()),
        };
        let Some((_, address)) = remote else {
            return Ok(Place::NoHosting);
        };
        Ok(place_of(&address, |remote| self.accounts.of_remote(remote)))
    }

    /// The server of the project with the token of the person.
    pub(crate) async fn server_of_the_project(&self) -> Result<(Server, Project), Trouble> {
        match self.place_of_the_reviews().await {
            Ok(Place::LoggedIn(project)) => {
                let server = self.server_of(&project.account).await?;
                Ok((server, project))
            }
            _ => Err(Trouble::WrongToken),
        }
    }

    /// A server with the token of an account. Without the token the person logs in again.
    async fn server_of(&self, account: &Account) -> Result<Server, Trouble> {
        match self.accounts.server(account).await {
            Ok(Some(server)) => Ok(server),
            Ok(None) => Err(Trouble::WrongToken),
            Err(error) => Err(Trouble::NoProgram(error.message)),
        }
    }
}

/// The place of a remote. An account says better than the name of the host what lives there.
fn place_of(remote: &str, account: impl Fn(&Hosting) -> Option<(Account, String)>) -> Place {
    let hosting = match Hosting::guessed(remote) {
        Ok(hosting) => hosting,
        Err(None) => return Place::NoHosting,
        Err(Some(host)) => return Place::Another(host),
    };
    match account(&hosting) {
        Some((account, path)) => Place::LoggedIn(Project { account, path }),
        None => Place::LoggedOut {
            kind: hosting.kind,
            address: accounts::server_of(&hosting.page),
        },
    }
}

impl ReviewSource for GitReviews {
    fn place(&self) -> BoxFuture<'static, Result<Place, String>> {
        let git = self.0.clone();
        Box::pin(async move { git.place_of_the_reviews().await })
    }

    fn log_in(
        &self,
        kind: Kind,
        address: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        let git = self.0.clone();
        Box::pin(async move {
            let address = accounts::address_of(&address).ok_or(Trouble::NotFound)?;
            let token = Token::new(&token).ok_or(Trouble::WrongToken)?;
            let server = git.accounts.server_with(kind, &address, token.clone());
            let person = match kind {
                Kind::GitLab => gitlab::me(&server).await?,
                Kind::GitHub => return Err(Trouble::NotFound),
            };
            let account = Account {
                kind,
                address,
                person,
            };
            let kept = git.accounts.keep(account, &token).await;
            kept.map_err(|error| Trouble::Refused {
                status: 0,
                words: error.message,
            })?;
            git.reviews.place_changed();
            Ok(())
        })
    }

    fn reviews(
        &self,
        project: &Project,
        filter: &Filter,
        page: u32,
    ) -> BoxFuture<'static, Result<Page, Trouble>> {
        let (git, project, filter) = (self.0.clone(), project.clone(), filter.clone());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            let me = &project.account.person.login;
            gitlab::reviews(&server, &project.path, me, &filter, page).await
        })
    }

    fn browse(&self, address: &str) {
        let (git, address) = (self.0.clone(), address.to_owned());
        let _ = git.host.background.start(String::new());
        let _ = address;
    }

    fn state(&self) -> &Arc<ReviewState> {
        &self.0.reviews
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::model::Person;

    #[test]
    fn g27_gt181_the_place_by_the_remote_and_the_accounts() {
        let nobody = |_: &Hosting| None;
        let remote = "git@git.example.com:team/shop.git";
        assert_eq!(
            place_of(remote, nobody),
            Place::LoggedOut {
                kind: Kind::GitLab,
                address: "https://git.example.com".into(),
            }
        );
        assert_eq!(place_of("../shop", nobody), Place::NoHosting);
        let other = place_of("https://bitbucket.org/team/shop", nobody);
        assert_eq!(other, Place::Another("bitbucket.org".into()));
        let account = Account {
            kind: Kind::GitLab,
            address: "https://git.example.com".into(),
            person: Person::default(),
        };
        let known = |hosting: &Hosting| Some((account.clone(), account.project(&hosting.page)?));
        let expected = Project {
            account: account.clone(),
            path: "team/shop".into(),
        };
        assert_eq!(place_of(remote, known), Place::LoggedIn(expected));
    }
}

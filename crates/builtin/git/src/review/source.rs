//! The window Merge Requests as the plugin reads it: the remote on the thread `git.read`, the server through `curl`, whose
//! output comes on the threads of the core (AR-4).

use std::sync::Arc;

use webcyclone_plugin_api::{
    BoxFuture,
    hosting::{Hosting, Kind},
    storage::Store,
};

use super::{
    Place, Project, ReviewSource, ReviewState,
    accounts::{self, Account},
    commands::NEW,
    create::{Beginning, Creation, NewReview},
    detail::{Act, Detail, Entry, ReviewCommit, ReviewFile, Revisions, Say},
    either,
    lines::Talk,
    model::{Filter, Page, Person, Time},
    seen::Seen,
    server::{Server, Token, Trouble},
    viewed::Viewed,
};
use crate::{Git, diff::DiffKey, hosting::remote_of, jira::Card, operations::Operation, worker};

/// The source of the window of the plugin.
pub(crate) struct GitReviews(pub(crate) Arc<Git>);

impl Git {
    /// Where the reviews of the project are, by its remote and the accounts of the person.
    pub(crate) async fn place_of_the_reviews(&self) -> Result<Place, String> {
        let Some(remote) = self.remote_of_the_project().await? else {
            return Ok(Place::NoRepository);
        };
        Ok(match remote {
            Some(address) => place_of(&address, |remote| self.accounts.of_remote(remote)),
            None => Place::NoHosting,
        })
    }

    /// The address of the remote of the project; `None`: no repository, `Some(None)`: no remote.
    async fn remote_of_the_project(&self) -> Result<Option<Option<String>>, String> {
        let Some((opened, _)) = self.known_repository().await else {
            return Ok(None);
        };
        let read = self
            .read
            .run(move |_| remote_of(&opened.repository.to_thread_local()));
        match read.await {
            Ok(remote) => Ok(Some(remote.map(|(_, address)| address))),
            Err(worker::Gone) => Err("reading the remotes panicked".into()),
        }
    }

    /// The page of the project, by its remote.
    async fn page_of_the_project(&self) -> Option<String> {
        let remote = self.remote_of_the_project().await.ok()???;
        Hosting::guessed(&remote).ok().map(|hosting| hosting.page)
    }

    fn seen_of(&self, project: &Project) -> Seen {
        let key = key_of("review-seen", project);
        let kept = self.host.storage.get(Store::Project, key);
        Seen::of(&kept.ok().flatten().unwrap_or_default())
    }

    fn keep_seen(&self, project: &Project, seen: &Seen) {
        // Without it the marks of the new ones are only wrong.
        let kept = Some(seen.kept());
        let key = key_of("review-seen", project);
        let _ = self.host.storage.set(Store::Project, key, kept);
    }

    /// The person opened a review: it is not new until it changes again.
    pub(crate) fn opened_review(&self, project: &Project, number: u64, updated: Time) {
        let mut seen = self.seen_of(project);
        seen.open(number, updated);
        self.keep_seen(project, &seen);
        self.reviews.opened(number);
    }

    /// The bytes of a file in a commit that only the server has (G28); `None`: the commit has no such file.
    pub(crate) async fn file_of_the_server(
        &self,
        project: &Project,
        commit: &str,
        path: &str,
    ) -> Result<Option<Vec<u8>>, Trouble> {
        let server = self.server_of(&project.account).await?;
        either::text(&server, &project.path, commit, path).await
    }

    fn viewed_of(&self, project: &Project) -> Viewed {
        let key = key_of("review-viewed", project);
        let kept = self.host.storage.get(Store::Project, key);
        Viewed::of(&kept.ok().flatten().unwrap_or_default())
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
    pub(super) async fn server_of(&self, account: &Account) -> Result<Server, Trouble> {
        match self.accounts.server(account).await {
            Ok(Some(server)) => Ok(server),
            Ok(None) => Err(Trouble::WrongToken),
            Err(error) => Err(Trouble::NoProgram(error.message)),
        }
    }
}

/// The key of what the person has seen of the reviews of a project, or has viewed of their files.
fn key_of(what: &str, project: &Project) -> String {
    let host = accounts::server_of(&project.account.address);
    // A key has 256 bytes at the most; two long paths with the same end share their marks.
    let path = format!("{host}/{}", project.path);
    let start = path.ceil_char_boundary(path.len().saturating_sub(200));
    format!("{what}:{}", &path[start..])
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

impl Git {
    /// Says something at a line of a review from the tab of a difference (G29). The page of the review may be closed, so what
    /// the server has now is read here.
    pub(crate) async fn say_at_a_line(
        self: Arc<Self>,
        talk: Talk,
        say: Say,
    ) -> Result<(), Trouble> {
        let (path, number) = (&talk.project.path, talk.number);
        let server = self.server_of(&talk.project.account).await?;
        either::act(&server, path, number, &Act::Say(say)).await?;
        if let Ok(timeline) = either::timeline(&server, path, number).await {
            let now = Talk::of(&talk.project, number, &talk.revisions, &timeline);
            self.keep_the_talk(now);
        }
        self.reviews.changed(number);
        Ok(())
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
            let address = accounts::address_of(&address).ok_or(Trouble::AnotherServer)?;
            let token = Token::new(&token).ok_or(Trouble::WrongToken)?;
            let mut account = Account {
                kind,
                address,
                person: Default::default(),
            };
            // The token goes to the server of the project only: not to an address with a slip in it.
            let page = git.page_of_the_project().await.unwrap_or_default();
            if account.project(&page).is_none() {
                return Err(Trouble::AnotherServer);
            }
            let server = git
                .accounts
                .server_with(kind, &account.address, token.clone());
            account.person = either::me(&server).await?;
            let kept = git.accounts.keep(account, &token).await;
            kept.map_err(|error| Trouble::Refused {
                status: 0,
                words: error.message,
            })?;
            git.reviews.place_changed();
            git.look_for_the_review(true);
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
            let page = either::reviews(&server, &project.path, &filter, page).await;
            let mut page = page?;
            let mut seen = git.seen_of(&project);
            if seen.mark(&mut page.reviews) {
                git.keep_seen(&project, &seen);
            }
            Ok(page)
        })
    }

    fn detail(
        &self,
        project: &Project,
        number: u64,
    ) -> BoxFuture<'static, Result<Detail, Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::detail(&server, &project.path, number).await
        })
    }

    fn files(
        &self,
        project: &Project,
        number: u64,
        commit: Option<&str>,
    ) -> BoxFuture<'static, Result<Vec<ReviewFile>, Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        let commit = commit.map(str::to_owned);
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::files(&server, &project.path, number, commit.as_deref()).await
        })
    }

    fn commits(
        &self,
        project: &Project,
        number: u64,
    ) -> BoxFuture<'static, Result<Vec<ReviewCommit>, Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::commits(&server, &project.path, number).await
        })
    }

    fn timeline(
        &self,
        project: &Project,
        number: u64,
    ) -> BoxFuture<'static, Result<Vec<Entry>, Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::timeline(&server, &project.path, number).await
        })
    }

    fn act(
        &self,
        project: &Project,
        number: u64,
        act: Act,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::act(&server, &project.path, number, &act).await?;
            git.reviews.changed(number);
            git.look_for_the_review(true);
            Ok(())
        })
    }

    fn keep_talk(&self, talk: Talk) {
        self.0.keep_the_talk(talk);
    }

    fn people(&self, project: &Project) -> BoxFuture<'static, Result<Vec<Person>, Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::people(&server, &project.path).await
        })
    }

    fn beginning(
        &self,
        project: &Project,
        source: Option<String>,
        target: Option<String>,
    ) -> BoxFuture<'static, Result<Beginning, Trouble>> {
        let (git, project) = (self.0.clone(), project.clone());
        Box::pin(async move { git.beginning(&project, source, target).await })
    }

    fn template(
        &self,
        project: &Project,
        name: &str,
    ) -> BoxFuture<'static, Result<String, Trouble>> {
        let (git, project, name) = (self.0.clone(), project.clone(), name.to_owned());
        Box::pin(async move {
            let server = git.server_of(&project.account).await?;
            either::template(&server, &project.path, &name).await
        })
    }

    fn create(
        &self,
        project: &Project,
        new: NewReview,
    ) -> BoxFuture<'static, Result<u64, Trouble>> {
        let state = self.0.reviews.clone();
        let id = state.begins_to_create();
        let creation = Creation {
            id,
            project: project.clone(),
            new,
        };
        let queued = self.0.enqueue(Operation::CreateReview(Box::new(creation)));
        Box::pin(async move {
            queued.map_err(|error| Trouble::NoProgram(error.message))?;
            loop {
                let seen = state.seen();
                if let Some(answer) = state.take_created(id) {
                    return answer;
                }
                state.after(seen).await;
            }
        })
    }

    fn cards(&self, text: &str) -> BoxFuture<'static, Vec<Card>> {
        let (jira, text) = (self.0.jira().clone(), text.to_owned());
        Box::pin(async move { jira.cards(&text).await })
    }

    fn open(&self, number: u64) {
        let _ = self.0.open_page(&number.to_string());
    }

    fn leave_the_new_one(&self) {
        let _ = self.0.host.native_views.close(NEW.into(), String::new());
    }

    fn upload(&self, project: &Project, file: &str) -> BoxFuture<'static, Result<String, Trouble>> {
        let (git, project, file) = (self.0.clone(), project.clone(), file.trim().to_owned());
        Box::pin(async move {
            // A path without a beginning is of the project.
            let file = match file.starts_with('/') {
                true => file,
                false => format!("{}/{file}", git.host.project.root().await),
            };
            let server = git.server_of(&project.account).await?;
            either::upload(&server, &project.path, &file).await
        })
    }

    fn open_diff(&self, revisions: &Revisions, files: &[ReviewFile], at: usize) {
        let keys = files.iter().map(|file| {
            let changed = &file.changed;
            let (old, new) = (&revisions.base, &revisions.head);
            DiffKey::between(old, new, changed.path.as_str(), changed.old_path.clone())
        });
        let keys: Vec<DiffKey> = keys.collect();
        let Some(key) = keys.get(at).cloned() else {
            return;
        };
        self.0.reviews.keep_files(keys);
        // A tab that does not open says so itself.
        let _ = self.0.open_diff(&key, true);
    }

    fn has_opened(&self, project: &Project, number: u64, updated: Time) {
        self.0.opened_review(project, number, updated);
    }

    fn viewed(&self, project: &Project, number: u64, files: &[ReviewFile]) -> Vec<bool> {
        let viewed = self.0.viewed_of(project);
        let files = files.iter();
        files.map(|file| viewed.has(number, file)).collect()
    }

    fn set_viewed(&self, project: &Project, number: u64, files: &[ReviewFile], is_viewed: bool) {
        let mut viewed = self.0.viewed_of(project);
        viewed.set(number, files, is_viewed);
        let key = key_of("review-viewed", project);
        // Without it the marks are only wrong the next time.
        let _ = (self.0.host.storage).set(Store::Project, key, Some(viewed.kept()));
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

//! The tab where the person logs in to SonarQube (L30, docs/decisions/0209): the address of the server and the token, in the
//! form of the login to Jira ([`super::jira`]) without the mail.

use std::sync::Arc;

use webcyclone_plugin_api::BoxFuture;
use webcyclone_view_api::{NativeView, NativeViews};

use super::jira::{Form, JiraLogin};
use crate::{
    jira::{Account, JiraSource},
    review::server::Trouble,
    sonar::{SonarSource, commands::LOGIN},
};

pub const SERVER: &str = "git-sonar-server";
pub const TOKEN: &str = "git-sonar-token";
pub const LOG_IN: &str = "git-sonar-log-in";
pub const REFUSAL: &str = "git-sonar-refusal";

static SONAR: Form = Form {
    root: "git-sonar-login",
    server: SERVER,
    mail: None,
    token: TOKEN,
    log_in: LOG_IN,
    cancel: "git-sonar-cancel",
    refusal: REFUSAL,
    title: "sonar.login",
    hint: "sonar.token-hint",
};

/// The source of the form: a login without a name.
struct WithoutAName(Arc<dyn SonarSource>);

impl JiraSource for WithoutAName {
    fn account(&self) -> Option<Account> {
        let account = self.0.account()?;
        Some(Account {
            address: account.address,
            login: String::new(),
            name: account.name,
        })
    }

    fn log_in(
        &self,
        address: String,
        _login: String,
        token: String,
    ) -> BoxFuture<'static, Result<(), Trouble>> {
        self.0.log_in(address, token)
    }

    fn leave(&self) {
        self.0.leave();
    }
}

/// The factory of the tab: for the plugin and for the tests, which give a source of their own.
pub fn add_sonar_with(views: &mut NativeViews, source: Arc<dyn SonarSource>) {
    NativeViews::add(views, LOGIN, move |_key: &str| {
        let source = Arc::new(WithoutAName(source.clone()));
        Box::new(JiraLogin::with(&SONAR, source)) as Box<dyn NativeView>
    });
}

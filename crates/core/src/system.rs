//! The service `system` of the host: what a plugin asks of the operating system (`system.wit`).

use std::{path::PathBuf, sync::Arc, thread};

use crate::{
    api::{BoxFuture, errors::ApiError, system::System},
    error::ErrorCode,
    project_paths::ProjectPaths,
    system_programs::open_url_with_the_system,
};

/// The schemes of the links that are opened (RUN-3): the browser and the mail program, nothing that runs or
/// reads a file.
const SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// What opens a link: the program of the system, or what a test puts in its place. Waits for it.
type Opener = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// The service. A clone is the same service.
#[derive(Clone)]
pub struct SystemService {
    opener: Opener,
}

impl SystemService {
    /// Opens links with the program of the system, never with one of the project.
    pub fn new(paths: Arc<ProjectPaths>) -> Self {
        Self::with_opener(move |url| {
            let root: PathBuf = paths.real_root().unwrap_or(paths.root()).to_owned();
            open_url_with_the_system(url, Some(&root))
        })
    }

    /// Opens links with `opener`, which waits until the link is taken: for tests.
    pub fn with_opener(
        opener: impl Fn(&str) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            opener: Arc::new(opener),
        }
    }
}

/// Why the link is not one that is opened.
pub(crate) fn refusal(url: &str) -> Option<&'static str> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Some("the link has spaces or control characters");
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return Some("the link has no scheme");
    };
    let scheme = scheme.to_ascii_lowercase();
    if !SCHEMES.contains(&scheme.as_str()) {
        return Some("the scheme of the link is not http, https or mailto");
    }
    let rest = match scheme.as_str() {
        "mailto" => rest,
        _ => match rest.strip_prefix("//") {
            Some(rest) => rest,
            None => return Some("the link has no `//` after the scheme"),
        },
    };
    match rest.is_empty() {
        true => Some("the link has nothing after the scheme"),
        false => None,
    }
}

impl System for SystemService {
    fn open_url(&self, url: String) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            let place = format!("service system, link {url}");
            if let Some(refusal) = refusal(&url) {
                return Err(ErrorCode::SystemUnsupportedUrl.error(
                    place,
                    refusal,
                    "a link of the scheme http, https or mailto, without spaces",
                    "open a file with the command editor.open-file; encode spaces as %20",
                ));
            }
            // The program waits until the system has taken the link: not on a thread of the runtime (AR-4).
            let (sender, receiver) = async_channel::bounded(1);
            let opener = self.opener.clone();
            let open = move || {
                let _ = sender.try_send(opener(&url));
            };
            let spawned = thread::Builder::new().name("open-url".into()).spawn(open);
            let opened = match spawned {
                Ok(_) => receiver.recv().await.unwrap_or_else(|_| {
                    Err("the thread that opened the link ended without an answer".into())
                }),
                Err(error) => Err(format!("no thread to open the link: {error}")),
            };
            opened.map_err(|message| {
                ErrorCode::SystemCannotOpen.error(
                    place,
                    message,
                    "a system that has an application for the link",
                    "install or choose an application for links of this kind, then repeat",
                )
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures_lite::future::block_on;

    use super::*;

    /// RUN-3: a link of the terminal opens in the browser or the mail program, and nothing else does: no
    /// file, no script, no other program.
    #[test]
    fn run3_only_links_of_the_browser_and_the_mail_are_opened() {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        let service = SystemService::with_opener(move |url| {
            seen.lock().unwrap().push(url.to_owned());
            Ok(())
        });
        let taken = [
            "https://example.org/a?b=c#d",
            "http://localhost:3000/",
            "HTTPS://Example.org",
            "mailto:someone@example.org",
        ];
        for url in taken {
            block_on(service.open_url(url.into())).unwrap_or_else(|error| panic!("{url}: {error}"));
        }
        assert_eq!(*opened.lock().unwrap(), taken);

        for (url, why) in [
            ("file:///etc/passwd", "scheme"),
            ("javascript:alert(1)", "scheme"),
            ("ftp://example.org", "scheme"),
            ("x-apple.systempreferences:", "scheme"),
            ("/usr/bin/true", "no scheme"),
            ("https:example.org", "`//`"),
            ("https://", "nothing after"),
            ("mailto:", "nothing after"),
            ("https://example.org/a b", "spaces"),
            ("https://example.org/\n", "control"),
        ] {
            let error = match block_on(service.open_url(url.into())) {
                Ok(()) => panic!("{url} was opened; expected a refusal: {why}"),
                Err(error) => error,
            };
            assert_eq!(error.code, "system.unsupported-url", "{url}");
            assert!(error.message.contains(why), "{url}: {error}");
            assert_eq!(error.place, format!("service system, link {url}"));
        }
        assert_eq!(opened.lock().unwrap().len(), taken.len(), "nothing more");
    }

    /// AG-6: what the system says when it cannot open the link reaches the plugin.
    #[test]
    fn ag6_a_link_the_system_cannot_open_is_an_error() {
        let service = SystemService::with_opener(|_| Err("no application for it".into()));
        let error = block_on(service.open_url("https://example.org".into())).unwrap_err();
        assert_eq!(error.code, "system.cannot-open");
        assert_eq!(error.message, "no application for it");
    }
}

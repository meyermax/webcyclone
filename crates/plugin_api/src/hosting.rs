//! The pages of a repository on its hosting (E9, ED-37, docs/decisions/0177; G31, docs/decisions/0199): of a place of the
//! code, of a directory, of a commit. The page of a place is of a commit, not of a branch, so it shows the same lines
//! later. The editor and the plugin `git` make them, so that a link is the same wherever it is copied. Nothing here asks
//! the hosting: an address is made of the address of the remote.

/// Where the repository is hosted: the page of the project, and how the hosting writes the pages of files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hosting {
    /// `https://github.com/owner/project`, without a slash at the end.
    pub page: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    GitHub,
    GitLab,
}

impl Kind {
    /// The name of the hosting, which is the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
        }
    }
}

/// The hostings that have other pages than these two, by the names in their hosts.
const OTHERS: [&str; 13] = [
    "bitbucket",
    "gitea",
    "forgejo",
    "codeberg",
    "gogs",
    "gitee",
    "azure",
    "visualstudio",
    "sr",
    "googlesource",
    "gerrit",
    "amazonaws",
    "sourceforge",
];

impl Hosting {
    /// The hosting of a remote by its address, as git keeps it: `https://…`, `ssh://…` or `git@host:owner/project.git`.
    /// `None` for a directory, and for a host whose name says nothing of its kind.
    pub fn of(remote: &str) -> Option<Self> {
        let (host, page) = page_of(remote)?;
        let kind = match () {
            () if is_named(&host, "github") => Kind::GitHub,
            () if is_named(&host, "gitlab") => Kind::GitLab,
            () => return None,
        };
        Some(Self { page, kind })
    }

    /// The same, but a host whose name says nothing is taken for a GitLab: `git.example.com` of a company is mostly one.
    /// The host is in the error when it is one of another kind, or there is none.
    pub fn guessed(remote: &str) -> Result<Self, Option<String>> {
        if let Some(known) = Self::of(remote) {
            return Ok(known);
        }
        let (host, page) = page_of(remote).ok_or(None)?;
        match OTHERS.iter().any(|name| is_named(&host, name)) {
            true => Err(Some(host)),
            false => Ok(Self {
                page,
                kind: Kind::GitLab,
            }),
        }
    }

    /// The page of the lines from `first` to `last`, from one, of the file `path` in the commit `revision`. `path` is from
    /// the root of the repository.
    pub fn link(&self, revision: &str, path: &str, first: usize, last: usize) -> String {
        let page = self.file(revision, path);
        let to = match self.kind {
            Kind::GitHub => "L",
            Kind::GitLab => "",
        };
        match first == last {
            true => format!("{page}#L{first}"),
            false => format!("{page}#L{first}-{to}{last}"),
        }
    }

    /// The page of a file in a commit.
    pub fn file(&self, revision: &str, path: &str) -> String {
        self.at("blob", revision, path)
    }

    /// The page of a directory in a commit; without a path the one of the root.
    pub fn directory(&self, revision: &str, path: &str) -> String {
        self.at("tree", revision, path)
    }

    /// The page of a commit.
    pub fn commit(&self, revision: &str) -> String {
        self.at("commit", revision, "")
    }

    fn at(&self, what: &str, revision: &str, path: &str) -> String {
        let page = &self.page;
        let apart = match self.kind {
            Kind::GitHub => "",
            Kind::GitLab => "-/",
        };
        let slash = if path.is_empty() { "" } else { "/" };
        format!("{page}/{apart}{what}/{revision}{slash}{}", escaped(path))
    }
}

/// The host of a remote and the page of its project; `None` for a directory.
fn page_of(remote: &str) -> Option<(String, String)> {
    let remote = remote.trim();
    let (host, path) = match remote.split_once("://") {
        Some(("https" | "http" | "ssh" | "git", rest)) => rest.split_once('/')?,
        Some(_) => return None,
        // The short form of ssh; `C:\\…` and `./…` are directories.
        None => remote
            .split_once(':')
            .filter(|(host, _)| host.contains('@'))?,
    };
    // Neither the name nor the password of the person goes into the link.
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let is_web = remote.starts_with("http");
    // The port of ssh is not the one of the pages.
    let host = match is_web {
        true => host,
        false => host.split(':').next()?,
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if host.is_empty() || !path.contains('/') {
        return None;
    }
    let scheme = match remote.starts_with("http://") {
        true => "http",
        false => "https",
    };
    Some((host.to_owned(), format!("{scheme}://{host}/{path}")))
}

/// Whether a part of the name of a host is this one.
fn is_named(host: &str, name: &str) -> bool {
    host.split(['.', ':', '-']).any(|part| part == name)
}

/// A path in an address: what is not a letter, a digit or one of `-._~/` is written by its bytes.
fn escaped(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                escaped.push(char::from(byte));
            }
            byte => escaped.push_str(&format!("%{byte:02X}")),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn e9_the_hosting_is_known_by_the_address_of_the_remote() {
        let page = |remote: &str| Hosting::of(remote).map(|hosting| (hosting.page, hosting.kind));
        let github = Some(("https://github.com/owner/project".to_owned(), Kind::GitHub));
        for remote in [
            "git@github.com:owner/project.git",
            "https://github.com/owner/project.git\n",
            "https://github.com/owner/project/",
            "https://person:secret@github.com/owner/project.git",
            "ssh://git@github.com:22/owner/project.git",
        ] {
            assert_eq!(page(remote), github, "{remote}");
        }
        let gitlab = "https://gitlab.example.com/group/team/project";
        let expected = Some((gitlab.to_owned(), Kind::GitLab));
        assert_eq!(
            page("git@gitlab.example.com:group/team/project.git"),
            expected
        );
        // The port of the pages stays, and so does the scheme.
        let local = "http://gitlab.local:8080/a/b";
        assert_eq!(page(local), Some((local.to_owned(), Kind::GitLab)));
    }

    #[test]
    fn e9_a_remote_without_pages_has_no_hosting() {
        for remote in [
            "",
            "/srv/git/project.git",
            "../project",
            "C:\\projects\\github",
            "file:///srv/github/project.git",
            "git@code.example.com:owner/project.git",
            "https://github.com/project",
            "https://notgithub.com/owner/project",
        ] {
            assert_eq!(Hosting::of(remote), None, "{remote}");
        }
    }

    #[test]
    fn e9_the_link_is_to_the_lines_of_a_commit() {
        let github = Hosting::of("git@github.com:owner/project.git").unwrap();
        assert_eq!(
            github.link("abc123", "src/main.ts", 7, 7),
            "https://github.com/owner/project/blob/abc123/src/main.ts#L7"
        );
        assert_eq!(
            github.link("abc123", "src/main.ts", 7, 9),
            "https://github.com/owner/project/blob/abc123/src/main.ts#L7-L9"
        );
        let gitlab = Hosting::of("git@gitlab.com:owner/project.git").unwrap();
        assert_eq!(
            gitlab.link("abc123", "src/[id] page/я#.ts", 7, 9),
            "https://gitlab.com/owner/project/-/blob/abc123/src/%5Bid%5D%20page/%D1%8F%23.ts#L7-9"
        );
    }

    /// G31, GT-191, GT-197: a host whose name says nothing is a GitLab, the known ones of another kind are none.
    #[test]
    fn g31_gt191_a_host_without_a_name_is_a_gitlab() {
        let guessed =
            |remote: &str| Hosting::guessed(remote).map(|hosting| (hosting.page, hosting.kind));
        let page = |page: &str, kind| Ok((page.to_owned(), kind));
        assert_eq!(
            guessed("git@git.example.com:group/team/project.git"),
            page("https://git.example.com/group/team/project", Kind::GitLab)
        );
        assert_eq!(
            guessed("git@github.com:owner/project.git"),
            page("https://github.com/owner/project", Kind::GitHub)
        );
        let other = |host: &str| Err(Some(host.to_owned()));
        assert_eq!(guessed("git@bitbucket.org:a/b.git"), other("bitbucket.org"));
        assert_eq!(guessed("https://git.sr.ht/~a/b"), other("git.sr.ht"));
        assert_eq!(guessed("/srv/git/project.git"), Err(None));
    }

    /// G31, GT-191, GT-102: a directory and a commit have pages of their own.
    #[test]
    fn g31_gt102_the_pages_of_a_directory_and_of_a_commit() {
        let github = Hosting::of("git@github.com:owner/project.git").unwrap();
        let page = "https://github.com/owner/project";
        assert_eq!(github.commit("abc"), format!("{page}/commit/abc"));
        assert_eq!(
            github.directory("abc", "a b"),
            format!("{page}/tree/abc/a%20b")
        );
        assert_eq!(github.file("abc", "a.ts"), format!("{page}/blob/abc/a.ts"));
        let gitlab = Hosting::of("git@gitlab.com:owner/project.git").unwrap();
        let page = "https://gitlab.com/owner/project/-";
        assert_eq!(gitlab.commit("abc"), format!("{page}/commit/abc"));
        assert_eq!(gitlab.directory("abc", ""), format!("{page}/tree/abc"));
        assert_eq!(gitlab.file("abc", "a.ts"), format!("{page}/blob/abc/a.ts"));
    }
}

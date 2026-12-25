//! The page of a place of the code on the hosting of its repository (E9, ED-37, docs/decisions/0177): what Copy GitHub
//! Link of WebStorm puts on the clipboard. The page is of a commit, not of a branch, so it shows the same lines later.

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

impl Hosting {
    /// The hosting of a remote by its address, as git keeps it: `https://…`, `ssh://…` or `git@host:owner/project.git`.
    /// `None` for a directory, and for a host whose name says nothing of its kind.
    pub fn of(remote: &str) -> Option<Self> {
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
        let named = |name: &str| host.split(['.', ':', '-']).any(|part| part == name);
        let kind = match () {
            () if named("github") => Kind::GitHub,
            () if named("gitlab") => Kind::GitLab,
            () => return None,
        };
        let scheme = match remote.starts_with("http://") {
            true => "http",
            false => "https",
        };
        Some(Self {
            page: format!("{scheme}://{host}/{path}"),
            kind,
        })
    }

    /// The page of the lines from the first to the last, from one, of the file `path` in the commit `revision`; of the whole
    /// file without them. `path` is from the root of the repository.
    pub fn link(&self, revision: &str, path: &str, lines: Option<(usize, usize)>) -> String {
        let page = &self.page;
        let path = escaped(path);
        let (blob, to) = match self.kind {
            Kind::GitHub => ("blob", "L"),
            Kind::GitLab => ("-/blob", ""),
        };
        let lines = match lines {
            None => String::new(),
            Some((first, last)) if first == last => format!("#L{first}"),
            Some((first, last)) => format!("#L{first}-{to}{last}"),
        };
        format!("{page}/{blob}/{revision}/{path}{lines}")
    }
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
            github.link("abc123", "src/main.ts", Some((7, 7))),
            "https://github.com/owner/project/blob/abc123/src/main.ts#L7"
        );
        assert_eq!(
            github.link("abc123", "src/main.ts", Some((7, 9))),
            "https://github.com/owner/project/blob/abc123/src/main.ts#L7-L9"
        );
        assert_eq!(
            github.link("abc123", "src/main.ts", None),
            "https://github.com/owner/project/blob/abc123/src/main.ts",
            "U35: the whole file"
        );
        let gitlab = Hosting::of("git@gitlab.com:owner/project.git").unwrap();
        assert_eq!(
            gitlab.link("abc123", "src/[id] page/я#.ts", Some((7, 9))),
            "https://gitlab.com/owner/project/-/blob/abc123/src/%5Bid%5D%20page/%D1%8F%23.ts#L7-9"
        );
    }
}

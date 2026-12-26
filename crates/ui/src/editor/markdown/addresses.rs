//! Where a link and a picture of a Markdown text lead: a page of the network, a heading of the same text, a file beside it.

use std::path::{Component, Path, PathBuf};

use crate::editor::language::documentation::{decoded, is_a_page};

/// What an address names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    Page(String),
    /// A heading of the text itself, by its name.
    Heading(String),
    File {
        file: PathBuf,
        /// From zero.
        line: Option<u32>,
    },
}

/// An address that a text in `file` has; `None`: it leads nowhere here. As on GitHub, `/` is the root of the project. A
/// path does not go out of the project, and for a file of a library not out of its directory: the address was written by
/// somebody else (SEC-1).
pub fn of(address: &str, file: &Path, root: &Path) -> Option<Address> {
    let address = address.trim();
    if is_a_page(address) {
        return Some(Address::Page(address.to_owned()));
    }
    let (path, part) = address.split_once('#').unwrap_or((address, ""));
    if path.is_empty() {
        let heading = decoded(part).filter(|heading| !heading.is_empty())?;
        return Some(Address::Heading(heading));
    }
    let path = path.split_once('?').map_or(path, |(path, _)| path);
    // `mailto:` and the like, and a computer of the network.
    let has_scheme = path.split('/').next().is_some_and(|it| it.contains(':'));
    if has_scheme || path.starts_with("//") {
        return None;
    }
    let path = decoded(path)?;
    let folder = file.parent()?;
    let wanted = match path.strip_prefix('/') {
        Some(path) => root.join(path),
        None => folder.join(path),
    };
    let wanted = without_steps(&wanted)?;
    let is_here = [root, folder].iter().any(|it| wanted.starts_with(it));
    let line = part.strip_prefix('L').map(|line| {
        let end = line.find(|sign: char| !sign.is_ascii_digit());
        &line[..end.unwrap_or(line.len())]
    });
    is_here.then(|| Address::File {
        file: wanted,
        line: line
            .and_then(|line| line.parse::<u32>().ok())
            .map(|line| line.saturating_sub(1)),
    })
}

/// The path without `.` and `..`; `None` when it goes over its start.
fn without_steps(path: &Path) -> Option<PathBuf> {
    let mut whole = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !whole.pop() {
                    return None;
                }
            }
            other => whole.push(other),
        }
    }
    Some(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn led(address: &str) -> Option<Address> {
        let root = Path::new("/p");
        of(address, &root.join("docs/guide.md"), root)
    }

    fn file(path: &str, line: Option<u32>) -> Option<Address> {
        Some(Address::File {
            file: path.into(),
            line,
        })
    }

    /// L5, LG-077: an address is a page, a heading or a file beside the text.
    #[test]
    fn l5_where_an_address_leads() {
        let page = Some(Address::Page("https://a.b/c#d".into()));
        assert_eq!(led("https://a.b/c#d"), page);
        assert_eq!(led("#usage"), Some(Address::Heading("usage".into())));
        assert_eq!(led("#%D0%B0-b"), Some(Address::Heading("\u{430}-b".into())));
        assert_eq!(led("a.md"), file("/p/docs/a.md", None));
        assert_eq!(
            led("./my%20pictures/a.png?raw=1"),
            file("/p/docs/my pictures/a.png", None)
        );
        assert_eq!(led("../src/a.ts#L12"), file("/p/src/a.ts", Some(11)));
        assert_eq!(led("../src/a.ts#L12-L20"), file("/p/src/a.ts", Some(11)));
        assert_eq!(led("a.md#usage"), file("/p/docs/a.md", None));
        assert_eq!(led("/README.md"), file("/p/README.md", None));
    }

    /// L5, SEC-1: an address does not go out of the project, to another computer or to another program.
    #[test]
    fn l5_sec1_an_address_stays_in_the_project() {
        for address in [
            "",
            "#",
            "../../etc/passwd",
            "../../../../../../a",
            "//server/share/a.png",
            "file:///etc/passwd",
            "mailto:a@b.c",
            "javascript:alert(1)",
            "data:image/png;base64,AAAA",
            "%2e%2e/%2e%2e/etc/passwd",
            "a%00.png",
            "%zz",
        ] {
            assert_eq!(led(address), None, "{address:?}");
        }
        let library = Path::new("/lib/x/README.md");
        let beside = of("img/a.png", library, Path::new("/p"));
        assert!(matches!(beside, Some(Address::File { .. })));
        assert_eq!(of("../y/a.png", library, Path::new("/p")), None);
    }
}

//! `file://` URIs for document paths.
//!
//! Project paths contain spaces and non-ASCII names, so every byte outside
//! the unreserved set is percent-encoded on the way out and decoded on the
//! way in.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    str::FromStr as _,
};

use lsp_types::Uri;

/// `file://` URI of a path. A relative path is resolved against the current
/// directory without touching the disk.
pub fn path_to_uri(path: &Path) -> Option<Uri> {
    let absolute = std::path::absolute(path).ok()?;
    let text = absolute.to_str()?;

    let mut uri = String::with_capacity(text.len() + 8);
    uri.push_str("file://");
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(byte as char);
            }
            _ => write!(uri, "%{byte:02X}").ok()?,
        }
    }
    Uri::from_str(&uri).ok()
}

/// Local path of a `file://` URI; `None` for any other scheme or host.
pub fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let text = uri.as_str();
    let scheme_end = text.find("://")?;
    if !text[..scheme_end].eq_ignore_ascii_case("file") {
        return None;
    }
    let rest = &text[scheme_end + 3..];
    let path = if rest.starts_with('/') {
        rest
    } else {
        rest.strip_prefix("localhost")
            .filter(|path| path.starts_with('/'))?
    };
    // A query or fragment is not part of the path.
    let path = path.split(['?', '#']).next()?;

    let mut bytes = Vec::with_capacity(path.len());
    let mut input = path.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = (input.next()? as char).to_digit(16)?;
            let low = (input.next()? as char).to_digit(16)?;
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_3_paths_round_trip_through_file_uris() {
        let cases = [
            ("/work/app/src/main.ts", "file:///work/app/src/main.ts"),
            (
                "/work/мой проект/файл 👋.ts",
                "file:///work/%D0%BC%D0%BE%D0%B9%20%D0%BF%D1%80%D0%BE%D0%B5%D0%BA%D1%82/%D1%84%D0%B0%D0%B9%D0%BB%20%F0%9F%91%8B.ts",
            ),
            ("/a/b#c?d%e.ts", "file:///a/b%23c%3Fd%25e.ts"),
        ];
        for (path, expected) in cases {
            let uri = path_to_uri(Path::new(path)).unwrap();
            assert_eq!(uri.as_str(), expected);
            assert_eq!(uri_to_path(&uri), Some(PathBuf::from(path)));
        }
    }

    #[test]
    fn nav_3_relative_paths_become_absolute_uris() {
        let uri = path_to_uri(Path::new("src/main.ts")).unwrap();
        let path = uri_to_path(&uri).unwrap();
        assert!(path.is_absolute());
        assert!(path.ends_with("src/main.ts"));
    }

    #[test]
    fn nav_3_uris_from_a_server_are_decoded() {
        // A URI the type itself refuses to parse can never reach `uri_to_path`.
        let decode = |text: &str| Uri::from_str(text).ok().and_then(|uri| uri_to_path(&uri));
        // Lower-case escapes and an explicit host, as some servers write them.
        assert_eq!(
            decode("file://localhost/tmp/%d1%84.ts"),
            Some(PathBuf::from("/tmp/ф.ts"))
        );
        assert_eq!(
            decode("FILE:///tmp/a%20b.ts#L10"),
            Some(PathBuf::from("/tmp/a b.ts"))
        );
        // Not a local file: the caller must not try to open it.
        assert_eq!(decode("https://example.com/lib.d.ts"), None);
        assert_eq!(decode("file://server/share/a.ts"), None);
        assert_eq!(decode("untitled:Untitled-1"), None);
        // Broken escapes and invalid UTF-8 are refused, not guessed.
        assert_eq!(decode("file:///tmp/%ZZ.ts"), None);
        assert_eq!(decode("file:///tmp/%FF.ts"), None);
    }
}

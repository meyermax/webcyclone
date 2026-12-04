//! `file:` URIs of paths, the way the server writes them.

/// `file://` and the path; every byte other than an unreserved character and `/` is `%XX`. On Windows
/// the drive comes after a slash: `file:///C:/a.ts`.
pub(crate) fn from_path(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = match path.starts_with('/') {
        true => path,
        false => format!("/{path}"),
    };
    let mut uri = String::with_capacity(path.len() + 7);
    uri.push_str("file://");
    for (index, byte) in path.bytes().enumerate() {
        let is_drive = index == 2 && byte == b':';
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) || is_drive {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// The absolute path of a `file:` URI; `None` for another scheme or a path that is not UTF-8.
pub(crate) fn to_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    // `file://host/share` is not a local path.
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(path.len());
    let mut chars = path.bytes();
    while let Some(byte) = chars.next() {
        if byte == b'%' {
            let high = chars.next()?;
            let low = chars.next()?;
            let hex = [high, low];
            let digits = std::str::from_utf8(&hex).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    // `/C:/a.ts` on Windows.
    let is_drive = path.len() > 2 && path.as_bytes()[2] == b':';
    if cfg!(windows) && is_drive {
        return Some(path[1..].replace('/', "\\"));
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav2_a_path_and_its_uri_are_the_same_file() {
        for (path, uri) in [
            ("/work/app/src/a.ts", "file:///work/app/src/a.ts"),
            (
                "/work/каталог с пробелом/#1/😀.ts",
                "file:///work/%D0%BA%D0%B0%D1%82%D0%B0%D0%BB%D0%BE%D0%B3%20%D1%81%20%D0%BF%D1%80%D0%BE%D0%B1%D0%B5%D0%BB%D0%BE%D0%BC/%231/%F0%9F%98%80.ts",
            ),
            ("/a%b/c+d.ts", "file:///a%25b/c%2Bd.ts"),
        ] {
            assert_eq!(from_path(path), uri);
            assert_eq!(to_path(uri).as_deref(), Some(path));
        }
        // The server may write the characters as they are.
        assert_eq!(
            to_path("file:///work/каталог/a.ts").as_deref(),
            Some("/work/каталог/a.ts")
        );
        assert_eq!(to_path("file://localhost/a.ts").as_deref(), Some("/a.ts"));
        for other in [
            "untitled:1",
            "file://server/share/a.ts",
            "file:///%ZZ",
            "file:///%FF",
        ] {
            assert_eq!(to_path(other), None, "{other}");
        }
        assert_eq!(from_path("C:\\work\\a.ts"), "file:///C:/work/a.ts");
    }
}

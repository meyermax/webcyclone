//! The pictures of a third-party plugin (`icons.icon.picture`, docs/decisions/0216, section 5): an SVG of a few shapes
//! from the folder `icons` of the plugin, which the window draws in one color of the theme.
//!
//! What a file may have is a list of what is allowed, not of what is not: the elements of shapes, their attributes, and
//! values of plain characters. So there is no script, no link, no picture in a picture, no entity, no style and no
//! font in it, whatever reads it later.

/// The folder of the pictures in the folder of a plugin.
pub const PICTURES: &str = "icons";

/// The biggest file of a picture, in bytes, and how many a plugin has.
pub const MAX_PICTURE: usize = 16 << 10;
pub const MAX_PICTURES: usize = 100;

const ELEMENTS: [&str; 9] = [
    "svg", "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon",
];

const ATTRIBUTES: [&str; 34] = [
    "xmlns",
    "width",
    "height",
    "viewBox",
    "fill",
    "fill-rule",
    "fill-opacity",
    "clip-rule",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-opacity",
    "opacity",
    "transform",
    "d",
    "x",
    "y",
    "rx",
    "ry",
    "cx",
    "cy",
    "r",
    "x1",
    "y1",
    "x2",
    "y2",
    "points",
    "id",
    "class",
    "version",
];

/// Whether a plugin may name `path` as a picture: a file `.svg` right in its folder [`PICTURES`].
pub fn is_picture_path(path: &str) -> bool {
    let name = path
        .strip_prefix(PICTURES)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|name| name.strip_suffix(".svg"));
    name.is_some_and(|name| {
        let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@');
        !name.is_empty() && !name.starts_with('.') && name.chars().all(is_plain)
    })
}

/// Why the text of a file is not a picture a plugin may have, or `Ok` when it is one.
pub fn check_picture(text: &str) -> Result<(), String> {
    if text.len() > MAX_PICTURE {
        return Err(format!("it has {} bytes", text.len()));
    }
    let mut rest = text.trim_start_matches('\u{FEFF}').trim();
    if let Some(after) = rest.strip_prefix("<?xml") {
        let end = after.find("?>").ok_or("its first line does not end")?;
        rest = after[end + 2..].trim_start();
    }
    let mut open: Vec<&str> = Vec::new();
    let mut is_drawn = false;
    loop {
        // Between the tags is nothing but blanks: a text would be words the core did not check.
        let at = rest.find('<').unwrap_or(rest.len());
        if !rest[..at].trim().is_empty() {
            return Err("it has a text between its elements".to_owned());
        }
        rest = &rest[at..];
        if rest.is_empty() {
            break;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            let end = comment.find("-->").ok_or("a comment does not end")?;
            rest = &comment[end + 3..];
            continue;
        }
        if let Some(closing) = rest.strip_prefix("</") {
            let end = closing.find('>').ok_or("a tag does not end")?;
            let name = closing[..end].trim_end();
            if open.pop() != Some(name) {
                return Err(format!("`</{name}>` closes what is not open"));
            }
            rest = &closing[end + 1..];
            continue;
        }
        if open.is_empty() && is_drawn {
            return Err("something follows the picture".to_owned());
        }
        let (name, is_closed, after) = element(&rest[1..])?;
        if open.is_empty() && name != "svg" {
            return Err(format!("it begins with `<{name}>`, not with `<svg>`"));
        }
        is_drawn = true;
        if !is_closed {
            open.push(name);
        }
        rest = after;
    }
    match open.last() {
        Some(name) => Err(format!("`<{name}>` is not closed")),
        None if !is_drawn => Err("it is empty".to_owned()),
        None => Ok(()),
    }
}

/// The name of the element that begins `text`, whether it closes itself, and what follows its tag.
fn element(text: &str) -> Result<(&str, bool, &str), String> {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == ':'))
        .ok_or("a tag does not end")?;
    let (name, mut rest) = text.split_at(end);
    if !ELEMENTS.contains(&name) {
        return Err(format!("the element `<{name}` is not a shape"));
    }
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("/>") {
            return Ok((name, true, after));
        }
        if let Some(after) = rest.strip_prefix('>') {
            return Ok((name, false, after));
        }
        let (attribute, after) = rest
            .split_once('=')
            .ok_or_else(|| format!("the tag of `<{name}>` does not end"))?;
        let attribute = attribute.trim_end();
        if !ATTRIBUTES.contains(&attribute) {
            let shown = crate::shown::shown_line(attribute, 40);
            return Err(format!(
                "the attribute `{shown}` of `<{name}>` is not one of a shape"
            ));
        }
        let after = after.trim_start();
        let quote = after
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))
            .ok_or_else(|| format!("the value of `{attribute}` has no quotes"))?;
        let (value, after) = after[1..]
            .split_once(quote)
            .ok_or_else(|| format!("the value of `{attribute}` does not end"))?;
        // The namespace is the one value with a colon and slashes.
        let is_plain = |c: char| {
            c.is_ascii_alphanumeric() || c.is_ascii_whitespace() || "#.,+-_%()".contains(c)
        };
        let is_fine = match attribute {
            "xmlns" => value == "http://www.w3.org/2000/svg",
            _ => value.chars().all(is_plain) && !value.to_ascii_lowercase().contains("url"),
        };
        if !is_fine {
            return Err(format!("the value of `{attribute}` is not one of a shape"));
        }
        rest = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<!-- Of the author. -->
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox='0 0 16 16' fill="none">
  <g transform="translate(1 1)"><path d="M1.5,2 L-3 4e-1Z" stroke="#6C707E"/></g>
  <circle cx="8" cy="8" r="3"></circle>
</svg>
"##;

    /// PL-9: a picture of shapes, as the programs that draw icons write it.
    #[test]
    fn s7_pl9_a_picture_of_shapes_is_one() {
        assert_eq!(check_picture(GOOD), Ok(()));
        assert_eq!(check_picture("<svg/>"), Ok(()));
    }

    /// SEC-1, PL-16: what is not a shape is refused, whatever it is called: a script, a handler, a link, a picture in
    /// the picture, a style, an entity, a text; and so is a file that is not whole.
    #[test]
    fn s7_sec1_a_picture_has_nothing_but_shapes() {
        let inside = |inside: &str| format!("<svg>{inside}</svg>");
        for bad in [
            inside("<script>alert(1)</script>"),
            inside("<image href=\"https://example.com/x.png\"/>"),
            inside("<use xlink:href=\"#a\"/>"),
            inside("<foreignObject/>"),
            inside("<style>path{fill:url(x)}</style>"),
            inside("<text>WebCyclone</text>"),
            inside("words"),
            inside("<path onclick=\"x()\" d=\"M0 0\"/>"),
            inside("<path style=\"fill:red\" d=\"M0 0\"/>"),
            inside("<path fill=\"url(#a)\" d=\"M0 0\"/>"),
            inside("<path fill=\"URL(#a)\" d=\"M0 0\"/>"),
            inside("<path d=\"&amp;\"/>"),
            inside("<path d=M0/>"),
            inside("<path d=\"M0 0/>"),
            inside("<PATH d=\"M0 0\"/>"),
            inside("<g>"),
            inside("</g>"),
            "<!DOCTYPE svg [<!ENTITY a \"b\">]><svg/>".to_owned(),
            "<svg xmlns=\"http://example.com\"/>".to_owned(),
            "<path d=\"M0 0\"/>".to_owned(),
            "<svg/><svg/>".to_owned(),
            "<svg".to_owned(),
            "<!-- ".to_owned(),
            String::new(),
            format!("<svg>{}</svg>", " ".repeat(MAX_PICTURE)),
        ] {
            assert!(check_picture(&bad).is_err(), "{bad}");
        }
    }

    /// PL-2, SEC-1: a picture is a file right in the folder of the pictures.
    #[test]
    fn s7_pl2_a_picture_is_named_in_its_folder() {
        for good in ["icons/words.svg", "icons/a-b_2@x.1.svg"] {
            assert!(is_picture_path(good), "{good}");
        }
        for bad in [
            "words.svg",
            "icons/.svg",
            "icons/..svg",
            "icons/a/b.svg",
            "icons/../src/a.svg",
            "/icons/a.svg",
            "icons/a.png",
            "icons\\a.svg",
            "icons/a b.svg",
            "",
        ] {
            assert!(!is_picture_path(bad), "{bad}");
        }
    }
}

//! The Smart Keys of JavaScript and TypeScript (E30, docs/decisions/0178): a string becomes a template when code is put into it,
//! what is pasted suits the place — a string, a comment, the elements of JSX.

use std::ops::Range;

use rune::Caret;

use super::{
    change::{Change, indentation_at, line_start, range_of, selected},
    scan::{self, Code, Kind, Place, Token},
};

/// The string with quotes around a range that may become a template: not a name of a module, of a property nor the value of
/// an attribute, which have to be strings.
fn string_around(code: &Code<'_>, range: &Range<usize>) -> Option<usize> {
    let index = code.word_place(range.start)?;
    let token = &code.tokens[index];
    let range_is_inside = token.is_closed() && range.end <= token.inside().end;
    if token.kind != Kind::String || !range_is_inside {
        return None;
    }
    let before = code.before(index).map(|before| code.text_of(before));
    let is_a_module = matches!(before, Some("from" | "import"));
    let has_a_colon = index + 1 < code.tokens.len() && code.is(index + 1, ":");
    let is_a_property = matches!(before, None | Some(",")) && has_a_colon;
    let is_in_an_element = token
        .parent()
        .is_some_and(|open| code.tokens[open].kind == Kind::Open(b'<'));
    // A string right in an element is the value of an attribute.
    (!is_a_module && !is_a_property && !is_in_an_element).then_some(index)
}

/// The words of a string as the ones of a template: its quote needs no backslash there, a backquote does.
fn as_template(words: &str, quote: char) -> String {
    let mut new = String::with_capacity(words.len());
    let mut characters = words.chars().peekable();
    while let Some(one) = characters.next() {
        match one {
            '\\' => match characters.next() {
                Some(next) if next == quote => new.push(next),
                Some(next) => new.extend([one, next]),
                None => new.push(one),
            },
            '`' => new.push_str("\\`"),
            // It starts no code in a string.
            '$' if characters.peek() == Some(&'{') => new.push_str("\\$"),
            _ => new.push(one),
        }
    }
    new
}

/// Turns a string into a template with `middle` in place of `range`; the caret is given by its place in `middle`.
fn into_template(
    text: &str,
    token: &Token,
    range: Range<usize>,
    middle: &str,
    caret: impl FnOnce(usize) -> Caret,
) -> Change {
    let inside = token.inside();
    let quote = text[token.start..].chars().next().unwrap_or('\'');
    let before = as_template(&text[inside.start..range.start], quote);
    let after = as_template(&text[range.end..inside.end], quote);
    let start = token.start + 1 + before.len();
    Change::new(
        vec![(token.range(), format!("`{before}{middle}{after}`"))],
        Some(vec![caret(start)]),
    )
}

/// `{` after `$` in a string with quotes: the string becomes a template with the caret between the braces.
pub fn brace(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let at = caret.focus;
    if !caret.is_empty() || !text[..at].ends_with('$') || text[..at].ends_with("\\$") {
        return None;
    }
    let code = Place::of(text, language, at).code(text, at..at, scan::NEAR)?;
    if !code.family.is_script() {
        return None;
    }
    let token = code.tokens[string_around(&code, &(at - 1..at))?];
    Some(into_template(text, &token, at - 1..at, "${}", |start| {
        Caret::caret(start + 2)
    }))
}

/// `$` over a selection in a template or in a string: the selection becomes code in it, and stays selected.
pub fn dollar(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let range = range_of(caret);
    if range.is_empty() || text[range.clone()].contains('\n') {
        return None;
    }
    let code = Place::of(text, language, range.start).code(text, range.clone(), scan::NEAR)?;
    if !code.family.is_script() {
        return None;
    }
    let words = text[range.clone()].to_owned();
    let middle = format!("${{{words}}}");
    let place = |start: usize| selected(start + 2..start + 2 + words.len(), caret);
    let index = code.word_place(range.start)?;
    let token = &code.tokens[index];
    if token.kind == Kind::Template && range.end <= token.inside().end {
        let change = vec![(range.clone(), middle)];
        return Some(Change::new(change, Some(vec![place(range.start)])));
    }
    let token = code.tokens[string_around(&code, &range)?];
    Some(into_template(text, &token, range.clone(), &middle, place))
}

/// Whether a place is in the words of a string or of a template: what is copied there has its backslashes already.
pub fn is_in_a_string(text: &str, at: usize, language: &str) -> bool {
    let code = Place::of(text, language, at).code(text, at..at, scan::NEAR);
    code.is_some_and(|code| {
        let words = code.word_place(at);
        words.is_some_and(|words| matches!(code.tokens[words].kind, Kind::String | Kind::Template))
    })
}

/// What is done with a text that is pasted.
#[derive(Clone, Copy, Debug)]
pub struct Pasting {
    /// Backslashes in a string.
    pub escapes: bool,
    /// Stars in a documentation.
    pub stars: bool,
    /// HTML becomes JSX.
    pub jsx: bool,
}

/// What is pasted, as the place needs it; `None`: as it is.
pub fn pasted(
    text: &str,
    caret: &Caret,
    language: &str,
    content: &str,
    rules: Pasting,
) -> Option<String> {
    let range = range_of(caret);
    let place = Place::of(text, language, range.start);
    let code = place.code(text, range.clone(), scan::NEAR)?;
    if let Some(index) = code.word_place(range.start) {
        let token = &code.tokens[index];
        if range.end > token.inside().end {
            return None;
        }
        return match token.kind {
            Kind::String if rules.escapes => {
                let quote = text[token.start..].chars().next()?;
                changed(content, escaped(content, quote))
            }
            // Code in a template is pasted for its code: only the backquote would end it.
            Kind::Template if rules.escapes => changed(content, content.replace('`', "\\`")),
            Kind::BlockComment if rules.stars => {
                let line = &text[line_start(text, range.start)..range.start];
                let has_stars = line.trim_start().starts_with('*') || line.contains("/**");
                let deep = indentation_at(text, range.start);
                let deep = if line.contains("/**") {
                    format!("{deep} ")
                } else {
                    deep.to_owned()
                };
                has_stars.then(|| with_stars(content, &deep)).flatten()
            }
            _ => None,
        };
    }
    let has_elements = matches!(code.family, scan::Family::Script { jsx: true });
    (rules.jsx && has_elements).then(|| jsx(content)).flatten()
}

fn changed(content: &str, new: String) -> Option<String> {
    (new != content).then_some(new)
}

fn escaped(content: &str, quote: char) -> String {
    let mut new = String::with_capacity(content.len());
    for one in content.chars() {
        match one {
            '\\' => new.push_str("\\\\"),
            '\n' => new.push_str("\\n"),
            '\r' => new.push_str("\\r"),
            '\t' => new.push_str("\\t"),
            _ if one == quote => new.extend(['\\', one]),
            _ => new.push(one),
        }
    }
    new
}

/// The lines after the first one with a star, unless they have it.
fn with_stars(content: &str, deep: &str) -> Option<String> {
    let mut lines = content.split('\n');
    let mut new = lines.next()?.to_owned();
    for line in lines {
        let words = line.trim_start();
        let words = words.strip_prefix('*').map_or(line, str::trim_start);
        new.push_str(&format!("\n{deep}* {words}"));
    }
    // The end of the comment would be in the words.
    changed(content, new.replace("*/", "*\\/"))
}

/// The attributes of HTML that JSX calls by another name.
const ATTRIBUTES: [(&str, &str); 26] = [
    ("accept-charset", "acceptCharset"),
    ("accesskey", "accessKey"),
    ("autocomplete", "autoComplete"),
    ("autofocus", "autoFocus"),
    ("autoplay", "autoPlay"),
    ("charset", "charSet"),
    ("class", "className"),
    ("colspan", "colSpan"),
    ("contenteditable", "contentEditable"),
    ("crossorigin", "crossOrigin"),
    ("datetime", "dateTime"),
    ("enctype", "encType"),
    ("for", "htmlFor"),
    ("frameborder", "frameBorder"),
    ("http-equiv", "httpEquiv"),
    ("inputmode", "inputMode"),
    ("maxlength", "maxLength"),
    ("minlength", "minLength"),
    ("novalidate", "noValidate"),
    ("playsinline", "playsInline"),
    ("readonly", "readOnly"),
    ("rowspan", "rowSpan"),
    ("spellcheck", "spellCheck"),
    ("srcset", "srcSet"),
    ("tabindex", "tabIndex"),
    ("usemap", "useMap"),
];
/// The elements without an end, which JSX wants closed.
const VOID: [&str; 13] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// HTML as elements of JSX: the names of the attributes, the styles as objects, the closed elements, the comments. `None`:
/// it is not HTML, or it is the same in JSX.
pub fn jsx(content: &str) -> Option<String> {
    let trimmed = content.trim_start();
    let is_markup = trimmed.strip_prefix('<').is_some_and(|rest| {
        rest.starts_with("!--") || rest.starts_with(|one: char| one.is_ascii_alphabetic())
    });
    if !is_markup || !content.contains('>') {
        return None;
    }
    let mut new = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find('<') {
        new.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            let (words, after) = comment.split_once("-->").unwrap_or((comment, ""));
            new.push_str(&format!("{{/*{}*/}}", words.replace("*/", "* /")));
            rest = after;
            continue;
        }
        let is_a_tag = rest[1..].starts_with(|one: char| one.is_ascii_alphabetic());
        let end = end_of_tag(rest).filter(|_| is_a_tag);
        let Some(end) = end else {
            new.push('<');
            rest = &rest[1..];
            continue;
        };
        new.push_str(&tag(&rest[..end]));
        rest = &rest[end..];
    }
    new.push_str(rest);
    changed(content, new)
}

/// The length of the tag at the start of a text: to its `>`, over the ones in the values of its attributes.
fn end_of_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    let mut depth = 0_i32;
    for (at, one) in text.char_indices() {
        match (quote, one) {
            (Some(open), _) if open == one => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(one),
            (None, '{') => depth += 1,
            (None, '}') => depth -= 1,
            (None, '>') if depth <= 0 => return Some(at + 1),
            _ => {}
        }
    }
    None
}

fn tag(text: &str) -> String {
    let inside = text[1..text.len() - 1].trim_end_matches('/');
    let is_closed = text.ends_with("/>");
    let end = inside
        .find(|one: char| one.is_whitespace())
        .unwrap_or(inside.len());
    let name = &inside[..end];
    let mut new = format!("<{name}");
    let mut rest = &inside[end..];
    while !rest.trim_start().is_empty() {
        let blanks = rest.len() - rest.trim_start().len();
        new.push_str(&rest[..blanks]);
        rest = &rest[blanks..];
        let end = rest
            .find(|one: char| one.is_whitespace() || one == '=')
            .unwrap_or(rest.len());
        // A piece without a name, such as `=`: kept as it is.
        let end = end.max(rest.chars().next().map_or(0, char::len_utf8));
        let attribute = &rest[..end];
        rest = &rest[end..];
        let value = rest.strip_prefix('=').map(|value| {
            let length = length_of_value(value);
            rest = &value[length..];
            &value[..length]
        });
        new.push_str(&attribute_of_jsx(attribute, value));
    }
    // The blanks before the end.
    new.push_str(rest);
    let is_void = VOID.contains(&name.to_ascii_lowercase().as_str());
    match is_closed || is_void {
        true => new.push_str(if is_closed { "/>" } else { " />" }),
        false => new.push('>'),
    }
    new
}

fn length_of_value(value: &str) -> usize {
    match value.chars().next() {
        Some(quote @ ('"' | '\'')) => value[1..].find(quote).map_or(value.len(), |end| end + 2),
        Some('{') => {
            let mut depth = 0_i32;
            let end = value.char_indices().find(|(_, one)| {
                depth += i32::from(*one == '{') - i32::from(*one == '}');
                depth == 0
            });
            end.map_or(value.len(), |(end, _)| end + 1)
        }
        _ => value.find(char::is_whitespace).unwrap_or(value.len()),
    }
}

fn camel(name: &str) -> String {
    let mut parts = name.split(['-', ':']);
    let mut new = parts.next().unwrap_or("").to_owned();
    for part in parts {
        let mut characters = part.chars();
        new.extend(characters.next().map(|first| first.to_ascii_uppercase()));
        new.push_str(characters.as_str());
    }
    new
}

fn attribute_of_jsx(name: &str, value: Option<&str>) -> String {
    let known = ATTRIBUTES.iter().find(|(html, _)| *html == name);
    let stays = name.starts_with("data-") || name.starts_with("aria-") || name.starts_with("{");
    let new = match known {
        Some((_, jsx)) => (*jsx).to_owned(),
        // `stroke-width`, `xlink:href`.
        None if !stays && name.contains(['-', ':']) => camel(name),
        None => name.to_owned(),
    };
    let Some(value) = value else {
        return new;
    };
    let quoted = value
        .strip_prefix(['"', '\''])
        .and_then(|value| value.strip_suffix(['"', '\'']));
    match quoted {
        Some(style) if name == "style" => format!("{new}={{{{{}}}}}", object_of_style(style)),
        // A value without quotes is one only in HTML.
        None if !value.starts_with('{') => format!("{new}=\"{value}\""),
        _ => format!("{new}={value}"),
    }
}

/// `color: red; font-size: 1px` as `color: 'red', fontSize: '1px'`.
fn object_of_style(style: &str) -> String {
    let declarations = style.split(';').filter_map(|one| one.split_once(':'));
    let properties = declarations.map(|(name, value)| {
        let name = name.trim();
        let name = match name.starts_with("--") {
            true => format!("'{name}'"),
            // `-webkit-a` is `WebkitA`.
            false => camel(name),
        };
        format!("{name}: '{}'", value.trim().replace('\'', "\\'"))
    });
    properties.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    fn typed(marked: &str, language: &str, f: fn(&str, &Caret, &str) -> Option<Change>) -> String {
        marked::run(marked, |text, carets| {
            f(text, &carets[0], language).unwrap_or_default()
        })
    }

    /// E30: `${` in a string makes a template of it, with its quotes and backquotes as a template has them.
    #[test]
    fn e30_a_brace_after_a_dollar_makes_a_template() {
        let ts = |marked: &str| typed(marked, "typescript", brace);
        assert_eq!(ts("a = 'b $‸ c';"), "a = `b ${‸} c`;");
        assert_eq!(ts("a = 'it\\'s ` $‸';"), "a = `it's \\` ${‸}`;");
        assert_eq!(ts("a = \"\\n ${b} $‸\";"), "a = `\\n \\${b} ${‸}`;");
        for same in [
            "a = 'b \\$‸';",
            "a = 'b ‸';",
            "`a $‸`",
            "$‸",
            "// '$‸'",
            "import a from '$‸';",
            "a = { '$‸': 1 };",
        ] {
            assert_eq!(ts(same), same);
        }
        assert_eq!(
            typed("a = <b c='$‸'/>;", "typescriptreact", brace),
            "a = <b c='$‸'/>;"
        );
        assert_eq!(typed("{\"a\": \"$‸\"}", "json", brace), "{\"a\": \"$‸\"}");
    }

    /// E30: `$` over a selection in a template or a string puts it into the code of the template.
    #[test]
    fn e30_a_dollar_over_a_selection_makes_it_code() {
        let ts = |marked: &str| typed(marked, "typescript", dollar);
        assert_eq!(ts("a = `b «c» d`;"), "a = `b ${«c»} d`;");
        assert_eq!(ts("a = 'b «c» d';"), "a = `b ${«c»} d`;");
        assert_eq!(ts("a = «b»;"), "a = «b»;");
        assert_eq!(ts("a = 'b «c' + 'd» e';"), "a = 'b «c' + 'd» e';");
        assert_eq!(ts("a = `b ‸c`;"), "a = `b ‸c`;");
    }

    const ALL: Pasting = Pasting {
        escapes: true,
        stars: true,
        jsx: true,
    };

    fn paste(marked: &str, language: &str, content: &str) -> Option<String> {
        let (text, carets) = marked::read(marked);
        pasted(&text, &carets[0], language, content, ALL)
    }

    /// E30: a text pasted into a string gets its backslashes, into a template only the ones of the backquotes.
    #[test]
    fn e30_a_pasted_text_is_escaped_in_a_string() {
        let into = |marked: &str, content: &str| paste(marked, "typescript", content);
        assert_eq!(
            into("a = '‸';", "it's \"b\"\n\\c").as_deref(),
            Some("it\\'s \"b\"\\n\\\\c")
        );
        assert_eq!(
            into("a = \"‸\";", "it's \"b\"").as_deref(),
            Some("it's \\\"b\\\"")
        );
        assert_eq!(
            into("a = `‸`;", "`${b}`\n").as_deref(),
            Some("\\`${b}\\`\n")
        );
        assert_eq!(into("a = '‸';", "bc"), None);
        assert_eq!(into("a = ‸;", "it's"), None);
        assert_eq!(
            paste("{\"a\": \"‸\"}", "json", "b\"\t").as_deref(),
            Some("b\\\"\\t")
        );
    }

    /// E30: each part of the pasting is turned off by itself.
    #[test]
    fn e30_the_parts_of_the_pasting() {
        let none = Pasting {
            escapes: false,
            stars: false,
            jsx: false,
        };
        for (marked, content) in [
            ("a = '‸';", "it's"),
            ("a = `‸`;", "`b`"),
            ("/**\n * ‸\n */", "a\nb"),
            ("a = <b>‸</b>;", "<br>"),
        ] {
            let (text, carets) = marked::read(marked);
            let with = |rules| pasted(&text, &carets[0], "typescriptreact", content, rules);
            assert!(with(ALL).is_some(), "{marked}");
            assert_eq!(with(none), None, "{marked}");
        }
    }

    /// E30: only the words of a string are in it, not its quotes, nor the code of a template.
    #[test]
    fn e30_a_place_in_a_string() {
        let is_in = |marked: &str| {
            let (text, carets) = marked::read(marked);
            is_in_a_string(&text, carets[0].focus, "typescript")
        };
        for inside in ["a = 'b‸'", "`‸a`"] {
            assert!(is_in(inside), "{inside}");
        }
        for outside in ["a = ‸'b'", "`a${‸b}`", "// 'a‸'", "a‸"] {
            assert!(!is_in(outside), "{outside}");
        }
    }

    /// E30: the lines pasted into a documentation get their stars.
    #[test]
    fn e30_lines_pasted_into_a_documentation_get_stars() {
        let into = |marked: &str, content: &str| paste(marked, "typescript", content);
        assert_eq!(
            into("  /**\n   * ‸\n   */", "a\n  b\n* c").as_deref(),
            Some("a\n   *   b\n   * c")
        );
        assert_eq!(into("/** ‸ */", "a\nb").as_deref(), Some("a\n * b"));
        assert_eq!(into("/**\n * ‸\n */", "a */").as_deref(), Some("a *\\/"));
        assert_eq!(into("/**\n * ‸\n */", "a"), None);
        assert_eq!(into("/*\n  ‸\n*/", "a\nb"), None);
    }

    /// E30: HTML pasted into JSX has the names, the styles and the ends JSX wants; what is JSX already stays.
    #[test]
    fn e30_pasted_html_becomes_jsx() {
        assert_eq!(length_of_value("{a: {b}} c"), 8);
        assert_eq!(length_of_value("'a b' c"), 5);
        let tsx = |content: &str| paste("a = <b>‸</b>;", "typescriptreact", content);
        assert_eq!(
            tsx("<label class=\"a\" for=b data-c='d'>E</label>").as_deref(),
            Some("<label className=\"a\" htmlFor=\"b\" data-c='d'>E</label>")
        );
        assert_eq!(
            tsx("<p style=\"color: red; font-size: 1px\">a<br><img src=\"b\"></p>").as_deref(),
            Some("<p style={{color: 'red', fontSize: '1px'}}>a<br /><img src=\"b\" /></p>")
        );
        assert_eq!(
            tsx("<!-- a --><path stroke-width=\"2\"/>").as_deref(),
            Some("{/* a */}<path strokeWidth=\"2\"/>")
        );
        assert_eq!(tsx("<A b={c > d} {...e} className=\"f\" />"), None);
        assert_eq!(tsx("a < b > c"), None);
        assert_eq!(paste("a = ‸;", "typescript", "<p class=\"a\"></p>"), None);
    }
}

//! Color schemes of the reference (U44, UI-110, docs/decisions/0192): its files `.icls` are XML. What a scheme there has a
//! color for and ours has not is left out; what is written out has the names of the reference, so that it opens there.

use std::fmt::Write as _;

use super::{Colors, LANGUAGES, PARTS, Scheme, What};

/// A longer file is no color scheme.
pub const LONGEST: u64 = 4 * 1024 * 1024;

/// The dark scheme of the reference and the light one: what a scheme does not list comes from the one it names.
const DARK: &str = "Darcula";
const LIGHT: &str = "Default";
const DARK_PARENTS: [&str; 4] = [DARK, "Dark", "Islands Dark", "High contrast"];

/// Where a color of ours is in a file of theirs: the first name that has a color counts, and the first one is written.
#[derive(Clone, Copy)]
enum Place {
    /// An option of `<colors>`.
    Color(&'static [&'static str]),
    /// The color of the words of an entry of `<attributes>`.
    Words(&'static [&'static str]),
    /// The color behind the words of an entry of `<attributes>`.
    Behind(&'static str),
}

fn place_of(part: &str) -> Place {
    use Place::{Behind, Color, Words};
    match part {
        "background" => Behind("TEXT"),
        "caret-row" => Color(&["CARET_ROW_COLOR"]),
        "selection" => Color(&["SELECTION_BACKGROUND"]),
        "caret" => Color(&["CARET_COLOR"]),
        "line-number" => Color(&["LINE_NUMBERS_COLOR"]),
        "keyword" => Words(&["DEFAULT_KEYWORD"]),
        "string" => Words(&["DEFAULT_STRING"]),
        "number" => Words(&["DEFAULT_NUMBER"]),
        "constant" => Words(&["DEFAULT_CONSTANT", "DEFAULT_STATIC_FIELD"]),
        "comment" => Words(&["DEFAULT_LINE_COMMENT", "DEFAULT_BLOCK_COMMENT"]),
        "doc-comment" => Words(&["DEFAULT_DOC_COMMENT"]),
        "function" => Words(&["DEFAULT_FUNCTION_DECLARATION", "DEFAULT_FUNCTION_CALL"]),
        "property" => Words(&["DEFAULT_INSTANCE_FIELD"]),
        "type" => Words(&["DEFAULT_CLASS_REFERENCE", "DEFAULT_CLASS_NAME"]),
        "variable" => Words(&["DEFAULT_LOCAL_VARIABLE", "DEFAULT_IDENTIFIER"]),
        "parameter" => Words(&["DEFAULT_PARAMETER"]),
        "operator" => Words(&["DEFAULT_OPERATION_SIGN"]),
        "punctuation" => Words(&["DEFAULT_BRACES", "DEFAULT_BRACKETS", "DEFAULT_PARENTHS"]),
        "regexp" => Words(&["JS.REGEXP"]),
        "tag" => Words(&["HTML_TAG_NAME"]),
        "attribute" => Words(&["DEFAULT_ATTRIBUTE", "HTML_ATTRIBUTE_NAME"]),
        "heading" => Words(&["MARKDOWN_HEADER_LEVEL_1"]),
        "link" => Words(&["CTRL_CLICKABLE"]),
        _ => Words(&["TEXT"]),
    }
}

/// The colors of single languages: the language, the part and the entry of `<attributes>`.
const OF_LANGUAGES: &[(&str, &str, &str)] = &[
    ("typescript", "keyword", "JS.KEYWORD"),
    ("typescript", "string", "JS.STRING"),
    ("typescript", "number", "JS.NUMBER"),
    ("typescript", "comment", "JS.LINE_COMMENT"),
    ("typescript", "doc-comment", "JS.DOC_COMMENT"),
    ("typescript", "function", "JS.GLOBAL_FUNCTION"),
    ("typescript", "property", "JS.INSTANCE_MEMBER_VARIABLE"),
    ("typescript", "type", "JS.CLASS"),
    ("typescript", "variable", "JS.LOCAL_VARIABLE"),
    ("typescript", "parameter", "JS.PARAMETER"),
    ("typescript", "operator", "JS.OPERATION_SIGN"),
    ("typescript", "punctuation", "JS.BRACES"),
    ("json", "keyword", "JSON.KEYWORD"),
    ("json", "string", "JSON.STRING"),
    ("json", "number", "JSON.NUMBER"),
    ("json", "property", "JSON.PROPERTY_KEY"),
    ("css", "keyword", "CSS.KEYWORD"),
    ("css", "string", "CSS.STRING"),
    ("css", "number", "CSS.NUMBER"),
    ("css", "comment", "CSS.COMMENT"),
    ("css", "function", "CSS.FUNCTION"),
    ("css", "property", "CSS.PROPERTY_NAME"),
    ("html", "attribute", "HTML_ATTRIBUTE_NAME"),
    ("html", "string", "HTML_ATTRIBUTE_VALUE"),
    ("html", "comment", "HTML_COMMENT"),
    ("markdown", "link", "MARKDOWN_LINK_TEXT"),
    ("markdown", "string", "MARKDOWN_CODE_SPAN"),
];

/// A tag of a file.
#[derive(Debug, PartialEq, Eq)]
enum Tag<'a> {
    /// Its name, its attributes, and whether it has nothing inside.
    Open(&'a str, Vec<(&'a str, String)>, bool),
    Close(&'a str),
}

/// The tags of an XML text one after another: the text between them, comments and declarations are not needed.
struct Tags<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Tags<'a> {
    type Item = Result<Tag<'a>, ()>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let begin = self.rest.find('<')?;
            self.rest = &self.rest[begin + 1..];
            let skipped = [("!--", "-->"), ("![CDATA[", "]]>"), ("?", "?>"), ("!", ">")];
            let skipped = skipped.iter().find(|(open, _)| self.rest.starts_with(open));
            let Some((_, close)) = skipped else {
                return Some(self.tag());
            };
            let Some(end) = self.rest.find(close) else {
                return Some(Err(()));
            };
            self.rest = &self.rest[end + close.len()..];
        }
    }
}

impl<'a> Tags<'a> {
    fn tag(&mut self) -> Result<Tag<'a>, ()> {
        if let Some(rest) = self.rest.strip_prefix('/') {
            let end = rest.find('>').ok_or(())?;
            self.rest = &rest[end + 1..];
            return Ok(Tag::Close(rest[..end].trim_end()));
        }
        let name = self.word()?;
        let mut attributes = Vec::new();
        loop {
            self.rest = self.rest.trim_start();
            if let Some(rest) = self.rest.strip_prefix("/>") {
                self.rest = rest;
                return Ok(Tag::Open(name, attributes, true));
            }
            if let Some(rest) = self.rest.strip_prefix('>') {
                self.rest = rest;
                return Ok(Tag::Open(name, attributes, false));
            }
            let key = self.word()?;
            let rest = self.rest.trim_start().strip_prefix('=').ok_or(())?;
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|it| ['"', '\''].contains(it));
            let rest = &rest[quote.ok_or(())?.len_utf8()..];
            let end = rest.find(quote.ok_or(())?).ok_or(())?;
            attributes.push((key, plain(&rest[..end])));
            self.rest = &rest[end + 1..];
        }
    }

    fn word(&mut self) -> Result<&'a str, ()> {
        let ends = |it: char| it.is_whitespace() || ['/', '>', '=', '<', '"', '\''].contains(&it);
        let end = self.rest.find(ends).filter(|end| *end > 0).ok_or(())?;
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        Ok(word)
    }
}

/// The five entities every XML text has; others stay as they are.
fn plain(value: &str) -> String {
    let value = value.replace("&lt;", "<").replace("&gt;", ">");
    let value = value.replace("&quot;", "\"").replace("&apos;", "'");
    value.replace("&amp;", "&")
}

fn escaped(value: &str) -> String {
    let value = value.replace('&', "&amp;").replace('<', "&lt;");
    value.replace('>', "&gt;").replace('"', "&quot;")
}

/// `rrggbb` without the zeros it begins with, or `rrggbbaa`, whose last two digits say how opaque it is.
fn color_of(value: &str) -> Option<u32> {
    let color = u32::from_str_radix(value, 16).ok()?;
    match value.len() {
        1..=6 => Some(color),
        8 => Some(color >> 8),
        _ => None,
    }
}

/// What a file says: the options of `<colors>`, and the ones of the entries of `<attributes>`.
#[derive(Default)]
struct Found {
    name: Option<String>,
    parent: Option<String>,
    colors: Vec<(String, u32)>,
    words: Vec<(String, u32)>,
    behind: Vec<(String, u32)>,
}

fn attribute<'a>(attributes: &'a [(&str, String)], name: &str) -> Option<&'a str> {
    let found = attributes.iter().find(|(key, _)| *key == name);
    found.map(|(_, value)| value.as_str())
}

fn found_in(text: &str) -> Option<Found> {
    let mut found = Found::default();
    // The names of the tags around, an option with its own name after a space.
    let mut around: Vec<String> = Vec::new();
    for tag in (Tags { rest: text }) {
        match tag.ok()? {
            Tag::Close(name) => {
                let last = around.pop()?;
                if last.split(' ').next() != Some(name) {
                    return None;
                }
            }
            Tag::Open(tag, attributes, is_empty) => {
                let name = attribute(&attributes, "name").unwrap_or_default();
                let value = attribute(&attributes, "value").and_then(color_of);
                let path: Vec<&str> = around.iter().map(String::as_str).collect();
                match (path.as_slice(), tag, value) {
                    ([], "scheme", _) => {
                        found.name = Some(name.to_owned());
                        let parent = attribute(&attributes, "parent_scheme");
                        found.parent = parent.map(str::to_owned);
                    }
                    // Another kind of file.
                    ([], ..) => return None,
                    (["scheme", "colors"], "option", Some(color)) => {
                        found.colors.push((name.to_owned(), color));
                    }
                    (["scheme", "attributes", entry, "value"], "option", Some(color)) => {
                        let entry = entry.strip_prefix("option ").unwrap_or_default();
                        match name {
                            "FOREGROUND" => found.words.push((entry.to_owned(), color)),
                            "BACKGROUND" => found.behind.push((entry.to_owned(), color)),
                            _ => {}
                        }
                    }
                    _ => {}
                }
                if !is_empty {
                    around.push(match tag {
                        "option" => format!("option {name}"),
                        _ => tag.to_owned(),
                    });
                }
            }
        }
    }
    (around.is_empty() && found.name.is_some()).then_some(found)
}

/// The scheme of a file `.icls`; `None`: the text is none.
pub fn read(text: &str) -> Option<Scheme> {
    let found = found_in(text)?;
    let of = |list: &[(String, u32)], names: &[&str]| {
        let mut names = names.iter();
        names.find_map(|name| {
            let entry = list.iter().find(|(entry, _)| entry == name);
            entry.map(|(_, color)| *color)
        })
    };
    let color = |place: Place| match place {
        Place::Color(names) => of(&found.colors, names),
        Place::Words(names) => of(&found.words, names),
        Place::Behind(name) => of(&found.behind, &[name]),
    };
    let ground = color(Place::Behind("TEXT"));
    // The ground says it best; a scheme without one has the ground of its parent.
    let is_dark = match ground {
        Some(ground) => {
            let [_, red, green, blue] = ground.to_be_bytes().map(u32::from);
            299 * red + 587 * green + 114 * blue < 128 * 1000
        }
        None => found
            .parent
            .as_deref()
            .is_some_and(|parent| DARK_PARENTS.contains(&parent)),
    };
    let mut scheme = Scheme::new(found.name.clone().unwrap_or_default(), is_dark);
    let colors = PARTS.iter();
    let colors = colors.filter_map(|(part, _)| Some((*part, color(place_of(part))?)));
    scheme.colors = colors.collect();
    for (language, _) in LANGUAGES {
        let own = OF_LANGUAGES.iter().filter(|(of, ..)| *of == language);
        let own = own.filter_map(|(_, part, name)| {
            let color = of(&found.words, &[*name])?;
            // The same color as in every language is no color of its own.
            let is_other = scheme.colors.get(part) != Some(&color);
            is_other.then_some((*part, color))
        });
        let own: Colors = own.collect();
        if !own.is_empty() {
            scheme.languages.insert(language, own);
        }
    }
    Some(scheme)
}

/// The text of a file `.icls` with every color as it is seen: `seen` gives the ones the scheme takes from the theme.
pub fn text(scheme: &Scheme, seen: impl Fn(&str, What) -> u32) -> String {
    let parent = if scheme.is_dark { DARK } else { LIGHT };
    let mut colors = String::new();
    let mut words = String::new();
    let mut entry = |name: &str, lines: &[(&str, u32)]| {
        let _ = write!(words, "    <option name=\"{name}\">\n      <value>\n");
        for (line, color) in lines {
            let _ = writeln!(
                words,
                "        <option name=\"{line}\" value=\"{color:06x}\" />"
            );
        }
        words += "      </value>\n    </option>\n";
    };
    for (part, what) in PARTS {
        let color = seen(part, what);
        match place_of(part) {
            Place::Color(names) => {
                let name = names[0];
                let _ = writeln!(
                    colors,
                    "    <option name=\"{name}\" value=\"{color:06x}\" />"
                );
            }
            // The text and the ground are one entry.
            Place::Behind(_) => {}
            Place::Words(["TEXT"]) => {
                let (ground, of_the_ground) = PARTS[0];
                let ground = seen(ground, of_the_ground);
                entry("TEXT", &[("FOREGROUND", color), ("BACKGROUND", ground)]);
            }
            Place::Words(names) => {
                // An entry that is of a language too has the color of the language.
                let is_own = |name: &str| {
                    OF_LANGUAGES.iter().any(|(language, part, of)| {
                        let own = scheme.languages.get(language);
                        *of == name && own.is_some_and(|colors| colors.contains_key(part))
                    })
                };
                for name in names.iter().filter(|name| !is_own(name)) {
                    entry(name, &[("FOREGROUND", color)]);
                }
            }
        }
    }
    for (language, part, name) in OF_LANGUAGES {
        let own = scheme.languages.get(language);
        if let Some(color) = own.and_then(|colors| colors.get(part)) {
            entry(name, &[("FOREGROUND", *color)]);
        }
    }
    let name = escaped(&scheme.name);
    format!(
        "<scheme name=\"{name}\" version=\"142\" parent_scheme=\"{parent}\">\n  <colors>\n{colors}  </colors>\n  \
         <attributes>\n{words}  </attributes>\n</scheme>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!-- <scheme> of a friend -->
<scheme name="Mono &amp; Co" version="142" parent_scheme="Default">
  <metaInfo>
    <property name="ide">WebStorm</property>
  </metaInfo>
  <option name="LINE_SPACING" value="1.2" />
  <colors>
    <option name="CARET_ROW_COLOR" value="3e3d32" />
    <option name="CARET_COLOR" value="ff" />
    <option name="SELECTION_BACKGROUND" value="" />
    <option name="LINE_NUMBERS_COLOR" value="90908aff"/>
  </colors>
  <attributes>
    <option name="TEXT">
      <value>
        <option name="FOREGROUND" value="f8f8f2" />
        <option name="BACKGROUND" value="272822" />
        <option name="EFFECT_TYPE" value="5" />
      </value>
    </option>
    <option name='DEFAULT_KEYWORD'><value><option name="FOREGROUND" value="f92672" /></value></option>
    <option name="DEFAULT_BLOCK_COMMENT"><value><option name="FOREGROUND" value="75715e" /></value></option>
    <option name="JS.KEYWORD"><value><option name="FOREGROUND" value="66d9ef" /></value></option>
    <option name="CSS.KEYWORD"><value><option name="FOREGROUND" value="f92672" /></value></option>
    <option name="JS.REGEXP" baseAttributes="DEFAULT_STRING" />
  </attributes>
</scheme>
"#;

    /// U44, UI-110: a scheme of the reference is read by its names; what it has and ours does not is left out.
    #[test]
    fn u44_ui110_a_scheme_of_the_reference_is_read() {
        let scheme = read(MONO).unwrap();
        assert_eq!(scheme.name, "Mono & Co");
        assert!(scheme.is_dark, "by its ground, not by its parent");
        let expected = [
            ("background", 0x0027_2822),
            ("caret-row", 0x003e_3d32),
            ("caret", 0x0000_00ff),
            ("line-number", 0x0090_908a),
            ("text", 0x00f8_f8f2),
            ("keyword", 0x00f9_2672),
            ("comment", 0x0075_715e),
        ];
        assert_eq!(scheme.colors, Colors::from(expected));
        assert_eq!(scheme.languages.len(), 1);
        let own = Colors::from([("keyword", 0x0066_d9ef)]);
        assert_eq!(scheme.languages["typescript"], own);

        let by_parent = |parent: &str| {
            let text = format!("<scheme name=\"a\" parent_scheme=\"{parent}\"></scheme>");
            read(&text).unwrap().is_dark
        };
        assert!(by_parent("Darcula") && !by_parent("Default"));
    }

    /// U44: a text that is no scheme, or not a whole one, is not taken for one.
    #[test]
    fn u44_ui110_another_text_is_no_scheme() {
        for text in [
            "",
            "keyword = 5",
            "<html><scheme name=\"a\"/></html>",
            "<scheme name=\"a\">",
            "<scheme name=\"a\"><colors></scheme></colors>",
            "<scheme name=\"a></scheme>",
            "<scheme name></scheme>",
            "<scheme name=\"a\"/",
            "<!-- <scheme name=\"a\"/>",
            "<",
            "</",
            "<scheme name=",
        ] {
            assert!(read(text).is_none(), "{text}");
        }
    }

    /// U44: what is written out is read back, with every color.
    #[test]
    fn u44_ui110_a_scheme_is_written_as_the_one_of_the_reference() {
        let mut scheme = read(MONO).unwrap();
        let text = text(&scheme, |part, _| {
            scheme.color(part, None).unwrap_or(0x0001_0203)
        });
        assert!(text.contains("name=\"Mono &amp; Co\""), "{text}");
        assert!(text.contains("parent_scheme=\"Darcula\""), "{text}");
        for (part, _) in PARTS {
            scheme.colors.entry(part).or_insert(0x0001_0203);
        }
        assert_eq!(read(&text), Some(scheme));
    }
}

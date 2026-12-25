//! The packages that a `package.json` names, with their places in the text. It is read as far as it goes: a person is typing
//! in it.

use std::ops::Range as Offsets;

/// The lists whose packages the package manager installs, and whether one of them may be missing. The ones of
/// `peerDependencies` are somebody else's to install.
const LISTS: [(&str, bool); 3] = [
    ("dependencies", false),
    ("devDependencies", false),
    ("optionalDependencies", true),
];

/// Every list with names of packages.
const NAMES: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
];

/// A field of the outer object or of an object in it whose value is a string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// The key of the object it is in; `None` in the outer one.
    pub list: Option<Offsets<usize>>,
    /// Inside of the quotes, as the rest.
    pub name: Offsets<usize>,
    pub value: Offsets<usize>,
}

/// A package of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub wanted: String,
    pub name_at: Offsets<usize>,
    pub wanted_at: Offsets<usize>,
    pub is_optional: bool,
}

/// Where the caret is, in a list of packages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// In the name of a package.
    Name(Offsets<usize>),
    /// In the version of the package with this name.
    Version(String, Offsets<usize>),
}

/// The end of a string whose first quote is before `from`: where its last quote is, or the end of the line.
fn end_of_string(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut at = from;
    while at < bytes.len() {
        match bytes[at] {
            b'"' | b'\n' => return at,
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
    text.len()
}

/// Calls `heard` for every string of the outer object and the objects in it: the list it is in, the key it is the value
/// of, and itself.
fn read(
    text: &str,
    mut heard: impl FnMut(Option<&Offsets<usize>>, Option<&Offsets<usize>>, Offsets<usize>),
) {
    // The keys that the open brackets are the values of.
    let mut open: Vec<Option<Offsets<usize>>> = Vec::new();
    let mut key: Option<Offsets<usize>> = None;
    let mut at = 0;
    while let Some(found) = text[at..].find(['"', '{', '}', '[', ']', ',']) {
        at += found + 1;
        match text.as_bytes()[at - 1] {
            b'"' => {
                let end = end_of_string(text, at);
                let string = at..end;
                at = (end + 1).min(text.len());
                let list = open.get(1).and_then(Option::as_ref);
                if matches!(open.len(), 1 | 2) {
                    heard(list, key.as_ref(), string.clone());
                }
                let is_a_key = key.is_none() && text[at..].trim_start().starts_with(':');
                key = is_a_key.then_some(string);
            }
            b'{' | b'[' => open.push(key.take()),
            b'}' | b']' => {
                open.pop();
                key = None;
            }
            _ => key = None,
        }
    }
}

pub fn fields(text: &str) -> Vec<Field> {
    let mut fields = Vec::new();
    read(text, |list, key, string| {
        if let Some(name) = key {
            fields.push(Field {
                list: list.cloned(),
                name: name.clone(),
                value: string,
            });
        }
    });
    fields
}

/// The value of a field of the outer object.
pub fn field<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut fields = fields(text).into_iter();
    let field = fields.find(|field| field.list.is_none() && &text[field.name.clone()] == name)?;
    Some(&text[field.value])
}

/// The packages that have to be installed.
pub fn dependencies(text: &str) -> Vec<Dependency> {
    let fields = fields(text).into_iter();
    let dependencies = fields.filter_map(|field| {
        let list = &text[field.list?];
        let (_, is_optional) = LISTS.into_iter().find(|(name, _)| *name == list)?;
        let name = &text[field.name.clone()];
        is_a_name(name).then(|| Dependency {
            name: name.to_owned(),
            wanted: text[field.value.clone()].to_owned(),
            name_at: field.name,
            wanted_at: field.value,
            is_optional,
        })
    });
    dependencies.collect()
}

/// What the caret is in, if it is in a string of a list of packages.
pub fn at(text: &str, caret: usize) -> Option<At> {
    let mut found = None;
    read(text, |list, key, string| {
        let is_here = string.start <= caret && caret <= string.end;
        let is_a_list = list.is_some_and(|list| NAMES.contains(&&text[list.clone()]));
        if is_here && is_a_list {
            found = Some(match key {
                Some(key) => At::Version(text[key.clone()].to_owned(), string),
                None => At::Name(string),
            });
        }
    });
    found
}

/// Whether it is the name of a package, and so a folder of `node_modules` and nothing above it.
pub fn is_a_name(name: &str) -> bool {
    let is_part = |part: &str| {
        let is_good =
            |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_' | '.' | '~');
        !part.is_empty() && !part.starts_with('.') && part.chars().all(is_good)
    };
    match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, name)| is_part(scope) && is_part(name)),
        None => is_part(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
  "name": "shop",
  "version": "1.0.0",
  "scripts": { "build": "vite build", "x": { "dependencies": "no" } },
  "files": ["dist", "dependencies"],
  "dependencies": {
    "react": "^18.2.0",
    "@scope/kit": "~1.0",
    "../up": "1"
  },
  "optionalDependencies": { "fsevents": "*" },
  "peerDependencies": { "vue": "3" }
}
"#;

    #[test]
    fn r26_the_packages_of_the_lists() {
        let found = dependencies(FILE);
        let found: Vec<_> = found
            .iter()
            .map(|it| (it.name.as_str(), it.wanted.as_str(), it.is_optional))
            .collect();
        assert_eq!(
            found,
            [
                ("react", "^18.2.0", false),
                ("@scope/kit", "~1.0", false),
                ("fsevents", "*", true),
            ],
            "what leads out of node_modules is no name"
        );
        let react = &dependencies(FILE)[0];
        assert_eq!(&FILE[react.name_at.clone()], "react");
        assert_eq!(&FILE[react.wanted_at.clone()], "^18.2.0");
        assert_eq!(field(FILE, "version"), Some("1.0.0"));
        assert_eq!(field(FILE, "build"), None, "it is a script");
        assert_eq!(field(FILE, "main"), None);
    }

    /// What a person has typed so far is read to its end, whatever is not closed.
    #[test]
    fn r26_a_file_that_is_being_typed() {
        for text in [
            "",
            "{",
            "{\"dependencies\": {\"a\": \"",
            "{\"dependencies\": {\"a\\",
            "]}\"",
            "{\"a\": \"\\",
        ] {
            fields(text);
            assert_eq!(
                dependencies(text).len(),
                usize::from(text.ends_with(": {\"a\": \"")),
                "{text}"
            );
        }
        let text = "{\"dependencies\": {\n  \"re\n  \"vite\": \"5\"\n}}";
        assert_eq!(
            at(text, text.find("re").unwrap() + 2),
            Some(At::Name(22..24))
        );
    }

    #[test]
    fn r26_where_the_caret_is() {
        let of = |word: &str| at(FILE, FILE.find(word).unwrap() + 1);
        assert!(matches!(of("react"), Some(At::Name(_))));
        assert!(matches!(of("^18"), Some(At::Version(name, _)) if name == "react"));
        assert!(matches!(of("vue"), Some(At::Name(_))));
        for word in ["shop", "vite build", "dist", "\"dependencies\": {\n"] {
            assert_eq!(of(word), None, "{word}");
        }
    }

    #[test]
    fn r26_the_names_of_packages() {
        for name in [
            "react",
            "@types/node",
            "lodash.merge",
            "JSONStream",
            "a_b-c",
        ] {
            assert!(is_a_name(name), "{name}");
        }
        for name in [
            "", "..", "../a", "a/b", "@a", "@a/", "@/b", "@a/../b", ".bin", "a b", "/etc",
        ] {
            assert!(!is_a_name(name), "{name}");
        }
    }
}

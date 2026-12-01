//! A package: what its `package.json` says that the window shows, or why it cannot be read.

use crate::{
    json::{self, ErrorKind, ParseError, Value},
    texts,
};

/// The name of the file of a package.
pub const PACKAGE_JSON: &str = "package.json";

/// The largest `package.json` the plugin reads, in bytes. The `package.json` of a large monorepo — hundreds
/// of dependencies and scripts — is tens of kilobytes; a file larger than this is not a manifest that a
/// person writes, and a file of a project that is not trusted may be made to cost the scan (finding 9 of the
/// review B, docs/decisions/0063).
pub const PACKAGE_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    /// The field `name`.
    pub name: Option<String>,
    /// In the order of the file.
    pub scripts: Vec<Script>,
    /// Why the file is not a package the window can show, for the user; the other packages work.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    /// What it runs, shown next to its name.
    pub command: String,
}

impl Package {
    /// The package of the text of a `package.json`.
    pub fn read(text: &str) -> Self {
        if text.len() > PACKAGE_LIMIT {
            let size = format!("{:.1} MB", text.len() as f64 / 1_000_000.);
            return Self::broken(texts::message("tree.too-large", &[("size", &size)]));
        }
        let value = match json::parse(text) {
            Ok(value) => value,
            Err(error) => return Self::broken(parse_error(&error)),
        };
        if !matches!(value, Value::Object(_)) {
            return Self::broken(texts::text("tree.not-an-object"));
        }
        let name = value.get("name").and_then(Value::as_str);
        let name = name
            .filter(|name| !name.trim().is_empty())
            .map(str::to_owned);
        let scripts = match value.get("scripts") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Object(members)) => {
                let scripts = members.iter().map(|(name, command)| match command {
                    Value::String(command) => Some(Script {
                        name: name.clone(),
                        command: command.clone(),
                    }),
                    _ => None,
                });
                match scripts.collect::<Option<Vec<_>>>() {
                    Some(scripts) => scripts,
                    None => return Self::with_problem(name, texts::text("tree.scripts")),
                }
            }
            Some(_) => return Self::with_problem(name, texts::text("tree.scripts")),
        };
        Self {
            name,
            scripts,
            problem: None,
        }
    }

    /// A file the service `documents` could not read: `reason` is its message.
    pub fn unreadable(reason: &str) -> Self {
        Self::broken(texts::message("tree.unreadable", &[("reason", reason)]))
    }

    fn broken(problem: String) -> Self {
        Self::with_problem(None, problem)
    }

    fn with_problem(name: Option<String>, problem: String) -> Self {
        Self {
            name,
            scripts: Vec::new(),
            problem: Some(problem),
        }
    }

    pub fn script(&self, name: &str) -> Option<&Script> {
        self.scripts.iter().find(|script| script.name == name)
    }
}

/// What is wrong with the JSON and where, for the user.
fn parse_error(error: &ParseError) -> String {
    let (line, column) = (error.line.to_string(), error.column.to_string());
    let at = [("line", line.as_str()), ("column", column.as_str())];
    match error.kind {
        ErrorKind::Unexpected(character) => {
            let shown = match character {
                '\n' => "\\n".to_owned(),
                '\t' => "\\t".to_owned(),
                character if character.is_control() => {
                    format!("\\u{{{:04x}}}", u32::from(character))
                }
                character => character.to_string(),
            };
            let mut arguments = vec![("character", shown.as_str())];
            arguments.extend(at);
            texts::message("tree.unexpected", &arguments)
        }
        ErrorKind::End => texts::message("tree.end", &at),
        ErrorKind::TooDeep => texts::message("tree.deep", &at),
    }
}

/// The directory of a `package.json`, the root is the empty path.
pub fn directory_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(directory, _)| directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str, command: &str) -> Script {
        Script {
            name: name.into(),
            command: command.into(),
        }
    }

    /// RUN-2 (finding 9 of the review B): a file over the limit is a package with a problem, not read.
    #[test]
    fn run2_a_package_json_over_the_limit_is_not_read() {
        let text = format!(
            "{{\"name\": \"big\", \"scripts\": {{\"x\": \"y\"}}, \"pad\": \"{}\"}}",
            " ".repeat(PACKAGE_LIMIT)
        );
        let package = Package::read(&text);
        assert!(
            package.scripts.is_empty(),
            "a file of {} bytes was read",
            text.len()
        );
        let problem = package.problem.unwrap_or_default();
        assert!(
            problem.contains("more than a package.json has"),
            "{problem}"
        );
    }

    #[test]
    fn run2_a_package_has_its_name_and_its_scripts_in_their_order() {
        let package = Package::read(
            r#"{"name": "web", "scripts": {"test": "vitest", "build": "vite build", "lint:fix": "eslint --fix ."}}"#,
        );
        assert_eq!(package.name.as_deref(), Some("web"));
        let expected = [
            script("test", "vitest"),
            script("build", "vite build"),
            script("lint:fix", "eslint --fix ."),
        ];
        assert_eq!(package.scripts, expected);
        assert_eq!(package.problem, None);
        assert_eq!(package.script("build"), Some(&expected[1]));

        // Without scripts, without a name: a package all the same.
        let bare = Package::read("{\"version\": \"1.0.0\", \"scripts\": null}");
        assert_eq!(bare, Package::default());
        assert_eq!(Package::read("{\"name\": \"  \"}").name, None);
    }

    /// RUN-2: a broken file says what is wrong and where; the user reads it in the window.
    #[test]
    fn run2_a_broken_package_json_says_what_is_wrong() {
        let problem = |text: &str| Package::read(text).problem.expect(text);
        assert_eq!(
            problem("{\n  \"name\": \"a\",\n}"),
            "Not JSON: “}” at line 3, column 1"
        );
        assert_eq!(
            problem("{\"name\": \"a\""),
            "Not JSON: the text ends at line 1, column 13"
        );
        assert_eq!(
            problem("{\"a\": \"x\ny\"}"),
            "Not JSON: “\\n” at line 1, column 9"
        );
        assert_eq!(
            problem("[1, 2]"),
            "Not a package: the JSON is not an object"
        );
        assert_eq!(
            problem("{\"name\": \"a\", \"scripts\": {\"build\": 1}}"),
            "The field “scripts” is not an object of texts"
        );
        let wrong = Package::read("{\"name\": \"a\", \"scripts\": [\"build\"]}");
        assert_eq!(wrong.name.as_deref(), Some("a"));
        assert!(wrong.scripts.is_empty() && wrong.problem.is_some());
        assert_eq!(
            Package::unreadable("the file is too big")
                .problem
                .as_deref(),
            Some("Cannot be read: the file is too big")
        );
        assert!(problem(&"[".repeat(200)).contains("128 levels"));
    }

    #[test]
    fn run2_the_directory_of_a_package() {
        assert_eq!(directory_of("package.json"), "");
        assert_eq!(directory_of("packages/web/package.json"), "packages/web");
    }
}

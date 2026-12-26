//! Which file is written in which language where the names of the languages do not say it (L14, LG-002, UI-170,
//! docs/decisions/0207): the patterns of the person, which come before the names a language brings itself, a few patterns
//! of the program after them, and the program in the first line of a script.

/// The files that the names of the languages leave out: `.env.staging.local`, `Dockerfile.worker`. After every name.
const USUAL: [(&str, &str); 3] = [
    (".env.*", "dotenv"),
    ("Dockerfile.*", "dockerfile"),
    ("Containerfile.*", "dockerfile"),
];

/// Patterns of names of files with the languages the person gives them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Associations(Vec<(String, String)>);

impl Associations {
    /// Pairs of a pattern and the id of a language. In a pattern `*` is any letters and `?` is one; it is about the name
    /// of a file, not about its directory. Of two that are the same the later one stands.
    pub fn new(pairs: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut own: Vec<(String, String)> = Vec::new();
        for (pattern, language) in pairs {
            own.retain(|(known, _)| !known.eq_ignore_ascii_case(&pattern));
            own.push((pattern, language));
        }
        Self(own)
    }

    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        let pairs = self.0.iter();
        pairs.map(|(pattern, language)| (pattern.as_str(), language.as_str()))
    }

    /// The language of a file: a whole name before a pattern, a longer pattern before a shorter one.
    pub fn language_of(&self, path: &str) -> Option<&str> {
        best(self.pairs(), path)
    }
}

/// The language that the usual names of files say, once no language has the name.
pub(crate) fn usual(path: &str) -> Option<&'static str> {
    best(USUAL.into_iter(), path)
}

fn best<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>, path: &str) -> Option<&'a str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let fitting = pairs.filter(|(pattern, _)| {
        let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
        fits(&pattern, &name)
    });
    let is_sign = |letter: char| matches!(letter, '*' | '?');
    let found = fitting.max_by_key(|(pattern, _)| {
        let plain = pattern.chars().filter(|letter| !is_sign(*letter)).count();
        (!pattern.contains(is_sign), plain)
    });
    found.map(|(_, language)| language)
}

/// Whether the name of a file is of a pattern, where the size of the letters counts: `*` is any letters and `?` is one.
pub fn name_fits(pattern: &str, name: &str) -> bool {
    let letters = |text: &str| text.chars().collect::<Vec<char>>();
    fits(&letters(pattern), &letters(name))
}

/// Whether a name is of a pattern. A `*` at the beginning is one letter at least: `.foo` has no extension.
fn fits(pattern: &[char], name: &[char]) -> bool {
    if name.is_empty() || pattern.strip_prefix(&['*']) == Some(name) {
        return false;
    }
    let (mut at, mut of) = (0, 0);
    // The last star, and how far the name was then: when the rest does not fit, the star takes one letter more.
    let mut star: Option<(usize, usize)> = None;
    while at < name.len() {
        match pattern.get(of) {
            Some('*') => {
                star = Some((of, at));
                of += 1;
            }
            Some(letter) if *letter == '?' || *letter == name[at] => {
                at += 1;
                of += 1;
            }
            _ => {
                let Some((before, taken)) = star else {
                    return false;
                };
                star = Some((before, taken + 1));
                (of, at) = (before + 1, taken + 1);
            }
        }
    }
    pattern[of..].iter().all(|letter| *letter == '*')
}

/// The language of a text whose name says none: a script by the program of its first line, such as
/// `#!/usr/bin/env -S node --test`, and the settings of a tool, `.prettierrc`, which are JSON or YAML.
pub(crate) fn of_text(path: &str, text: &str) -> Option<&'static str> {
    if let Some(script) = text.strip_prefix("#!") {
        return of_program(script.lines().next()?);
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let is_of_a_tool = name.starts_with('.') && name.ends_with("rc") && name.len() > 3;
    if !is_of_a_tool {
        return None;
    }
    if text.trim_start().starts_with('{') {
        return Some("jsonc");
    }
    let mut lines = text.lines().map(str::trim);
    let first = lines.find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let is_a_key = |key: &str| {
        !key.is_empty()
            && key
                .chars()
                .all(|letter| letter.is_alphanumeric() || "_-\"'".contains(letter))
    };
    let (key, rest) = first.split_once(':')?;
    (is_a_key(key) && (rest.is_empty() || rest.starts_with(' '))).then_some("yaml")
}

/// The language a program of the first line reads.
fn of_program(line: &str) -> Option<&'static str> {
    let name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
    let mut words = line.split_whitespace();
    let mut program = name(words.next()?);
    if program == "env" {
        // Its options and the variables it sets.
        let mut own = words.filter(|word| !word.starts_with('-') && !word.contains('='));
        program = name(own.next()?);
    }
    let program = program.trim_end_matches(|sign: char| sign.is_ascii_digit() || sign == '.');
    Some(match program {
        "sh" | "bash" | "dash" | "ksh" | "zsh" | "ash" => "shellscript",
        "node" | "nodejs" => "javascript",
        "bun" | "deno" | "tsx" | "ts-node" => "typescript",
        "make" => "makefile",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn associations(pairs: &[(&str, &str)]) -> Associations {
        let pairs = pairs.iter();
        Associations::new(pairs.map(|(pattern, language)| ((*pattern).into(), (*language).into())))
    }

    /// LG-002, E52: a whole name comes before a pattern, a longer pattern before a shorter one, and the size of the
    /// letters says nothing.
    #[test]
    fn l14_lg002_e52_a_pattern_says_the_language_of_a_file() {
        let own = associations(&[
            ("*.foo", "typescript"),
            ("Jakefile", "javascript"),
            ("*.d.foo", "json"),
            ("*.x", "css"),
            ("a?.log", "log"),
            ("access*", "access"),
            ("*.X", "scss"),
            ("notes", "whole"),
            ("notes*", "pattern"),
            ("todo*", "pattern"),
            ("todo", "whole"),
        ]);
        for (path, language) in [
            ("src/a.foo", Some("typescript")),
            ("src/A.FOO", Some("typescript")),
            ("a.d.foo", Some("json")),
            ("tools/jakefile", Some("javascript")),
            ("a.x", Some("scss")),
            ("a1.log", Some("log")),
            ("access", Some("access")),
            ("access-2026.log", Some("access")),
            ("notes", Some("whole")),
            ("todo", Some("whole")),
            ("todos", Some("pattern")),
            ("a.foot", None),
            ("foo", None),
            (".foo", None),
            ("Jakefile.txt", None),
            ("a12.log", None),
            ("", None),
        ] {
            assert_eq!(own.language_of(path), language, "{path}");
        }
        assert_eq!(own.pairs().count(), 10, "one pattern once");
    }

    #[test]
    fn l14_lg002_the_usual_names_of_files() {
        for (path, language) in [
            ("api/.env.staging.local", Some("dotenv")),
            ("Dockerfile.worker", Some("dockerfile")),
            ("containerfile.web", Some("dockerfile")),
            (".env", None),
            ("Dockerfile", None),
        ] {
            assert_eq!(usual(path), language, "{path}");
        }
    }

    /// UI-170: the first line of a script says its program; the settings of a tool are JSON or YAML.
    #[test]
    fn l14_ui170_the_text_says_the_language() {
        for (path, text, language) in [
            ("deploy", "#!/bin/sh\nls\n", Some("shellscript")),
            ("deploy", "#!/usr/bin/env bash", Some("shellscript")),
            ("cli", "#!/usr/bin/env -S node --test\n", Some("javascript")),
            (
                "cli",
                "#!/usr/bin/env NODE_ENV=a deno run\n",
                Some("typescript"),
            ),
            ("cli", "#!/opt/bin/zsh5.9 -f\n", Some("shellscript")),
            ("cli", "#!/usr/bin/python3\n", None),
            ("cli", "#!/usr/bin/env\n", None),
            ("cli", "#!", None),
            (".prettierrc", "\n{ \"semi\": false }\n", Some("jsonc")),
            (".prettierrc", "# One\nsemi: false\n", Some("yaml")),
            (".nvmrc", "22\n", None),
            (".vimrc", "set number\n", None),
            ("notes", "semi: false\n", None),
        ] {
            assert_eq!(of_text(path, text), language, "{path}: {text}");
        }
    }
}

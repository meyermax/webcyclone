//! Which directories the search for `package.json` does not enter: `node_modules`, `.git`, symbolic links,
//! and the directories that a `.gitignore` leaves out, such as `dist` or `.next` (docs/decisions/0060).
//!
//! Of the rules of `.gitignore` (the manual of git, `gitignore(5)`) only what decides about a directory is
//! needed: a rule for files (`*.log`) never matches one. The plugin depends on the plugin API alone (AR-3), so
//! the matcher is here: `*`, `?`, `**`, classes `[a-z]` and `[!a]`, `!` that takes a directory back, a `/`
//! at the start or in the middle that ties the rule to the directory of its file, `/` at the end.

use std::sync::Arc;

/// Never entered, whatever the rules say: what packages install, and what git keeps for itself.
pub fn is_never_entered(name: &str) -> bool {
    matches!(name, "node_modules" | ".git")
}

/// The rules of one `.gitignore`, for the paths below its directory.
#[derive(Debug, Default)]
pub struct Rules(Vec<Rule>);

#[derive(Debug)]
struct Rule {
    /// `!`: the directory is entered after all.
    negated: bool,
    /// Matched against the path from the directory of the file, not against the name alone.
    anchored: bool,
    pattern: Vec<char>,
}

impl Rules {
    pub fn parse(text: &str) -> Self {
        let rules = text.lines().filter_map(|line| {
            let line = line.trim_end();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (negated, line) = match line.strip_prefix('!') {
                Some(line) => (true, line),
                None => (false, line.strip_prefix('\\').unwrap_or(line)),
            };
            let line = line.strip_suffix('/').unwrap_or(line);
            let anchored = line.contains('/');
            // `**/name` is tied to the directory too, and its `**/` matches any depth.
            let line = line.strip_prefix('/').unwrap_or(line);
            (!line.is_empty()).then(|| Rule {
                negated,
                anchored,
                pattern: line.chars().collect(),
            })
        });
        Self(rules.collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What the last rule that matches a directory says: `Some(true)` left out, `Some(false)` taken back.
    fn decides(&self, path: &str) -> Option<bool> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (path, name): (Vec<char>, Vec<char>) = (path.chars().collect(), name.chars().collect());
        let last = self.0.iter().rev().find(|rule| match rule.anchored {
            true => glob(&rule.pattern, &path),
            false => glob(&rule.pattern, &name),
        });
        last.map(|rule| !rule.negated)
    }
}

/// The rules that hold in a directory: of its `.gitignore` files and the ones above it, the deepest first.
#[derive(Clone, Debug, Default)]
pub struct Chain(Vec<(String, Arc<Rules>)>);

impl Chain {
    /// With the rules of the `.gitignore` of `directory`.
    pub fn with(&self, directory: &str, rules: Arc<Rules>) -> Self {
        let mut levels = vec![(directory.to_owned(), rules)];
        levels.extend(self.0.iter().cloned());
        Self(levels)
    }

    /// Whether a directory of the project is left out. Its parent is not.
    pub fn ignores(&self, path: &str) -> bool {
        for (directory, rules) in &self.0 {
            let relative = match directory.as_str() {
                "" => path,
                directory => match path
                    .strip_prefix(directory)
                    .and_then(|rest| rest.strip_prefix('/'))
                {
                    Some(relative) => relative,
                    None => continue,
                },
            };
            if let Some(ignored) = rules.decides(relative) {
                return ignored;
            }
        }
        false
    }
}

/// A pattern of `.gitignore` against a path: `*` and `?` stay inside one name, `**` does not.
fn glob(pattern: &[char], text: &[char]) -> bool {
    match pattern {
        [] => text.is_empty(),
        // `**/` is any number of whole directories, `**` elsewhere anything.
        ['*', '*', rest @ ..] => match rest.strip_prefix(&['/']) {
            Some(rest) => (0..=text.len())
                .filter(|&at| at == 0 || text[at - 1] == '/')
                .any(|at| glob(rest, &text[at..])),
            None => (0..=text.len()).any(|at| glob(rest, &text[at..])),
        },
        ['*', rest @ ..] => {
            let name = text
                .iter()
                .take_while(|&&character| character != '/')
                .count();
            (0..=name).any(|at| glob(rest, &text[at..]))
        }
        ['?', rest @ ..] => match text {
            [character, text @ ..] if *character != '/' => glob(rest, text),
            _ => false,
        },
        ['[', rest @ ..] => match (class(rest), text) {
            (Some((matches, rest)), [character, text @ ..]) => {
                *character != '/' && matches(*character) && glob(rest, text)
            }
            // Not a class: a `[` as it is.
            (None, ['[', text @ ..]) => glob(rest, text),
            _ => false,
        },
        ['\\', escaped, rest @ ..] => text.first() == Some(escaped) && glob(rest, &text[1..]),
        [character, rest @ ..] => text.first() == Some(character) && glob(rest, &text[1..]),
    }
}

/// A class after its `[`: the test of a character and the pattern after its `]`.
fn class(pattern: &[char]) -> Option<(impl Fn(char) -> bool + '_, &[char])> {
    let (negated, body) = match pattern {
        ['!' | '^', body @ ..] => (true, body),
        body => (false, body),
    };
    // A `]` right after the start is a character of the class.
    let end = body
        .iter()
        .skip(1)
        .position(|&character| character == ']')?
        + 1;
    let (members, rest) = (&body[..end], &body[end + 1..]);
    let matches = move |character: char| {
        let mut found = false;
        let mut at = 0;
        while at < members.len() {
            if at + 2 < members.len() && members[at + 1] == '-' {
                found |= (members[at]..=members[at + 2]).contains(&character);
                at += 3;
            } else {
                found |= members[at] == character;
                at += 1;
            }
        }
        found != negated
    };
    Some((matches, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(files: &[(&str, &str)]) -> Chain {
        let mut chain = Chain::default();
        for (directory, text) in files {
            chain = chain.with(directory, Arc::new(Rules::parse(text)));
        }
        chain
    }

    #[test]
    fn run2_the_directories_a_gitignore_leaves_out_are_not_entered() {
        let chain = chain(&[(
            "",
            "# built\ndist/\n/coverage\n.next\n*.log\nout*\n**/tmp\ngen/**/cache\n[Bb]uild\n!keep-out\n",
        )]);
        for (path, ignored) in [
            ("dist", true),
            ("packages/web/dist", true),
            ("coverage", true),
            ("packages/web/coverage", false),
            (".next", true),
            ("apps/site/.next", true),
            ("logs", false),
            ("output", true),
            ("keep-out", false),
            ("a/b/tmp", true),
            ("gen/cache", true),
            ("gen/x/y/cache", true),
            ("other/gen/cache", false),
            ("Build", true),
            ("build", true),
            ("builds", false),
            ("packages/web", false),
            ("пакеты", false),
        ] {
            assert_eq!(chain.ignores(path), ignored, "{path}");
        }
        assert!(is_never_entered("node_modules") && is_never_entered(".git"));
        assert!(!is_never_entered("packages"));
    }

    /// A deeper `.gitignore` is stronger and holds below its directory only.
    #[test]
    fn run2_nested_rules_hold_below_their_directory() {
        let chain = chain(&[
            ("", "generated\nfixtures\n"),
            ("packages/app", "!generated\n/local\nтайное/\n"),
        ]);
        for (path, ignored) in [
            ("generated", true),
            ("packages/app/generated", false),
            ("packages/app/src/generated", false),
            ("packages/app/local", true),
            ("packages/app/src/local", false),
            ("packages/app/тайное", true),
            ("packages/app/fixtures", true),
            ("packages/application/generated", true),
        ] {
            assert_eq!(chain.ignores(path), ignored, "{path}");
        }
        assert!(Rules::parse("# only a comment\n\n").is_empty());
    }
}

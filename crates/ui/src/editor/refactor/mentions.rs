//! Where the comments and the strings of a text speak of a file that moves (N17): "Search in comments and strings" of the
//! dialogs. A file is spoken of by its path from the root or, when it gets another name, by its name with the end; a
//! directory only by its path. A path of another file that ends with the same name is not it.

use std::ops::Range;

use super::paths::{Move, directory, last};
use crate::editor::structure::{Kind, Structure};

/// The places of a text and what stands there after the move.
pub fn mentions(structure: &Structure, text: &str, change: &Move) -> Vec<(Range<usize>, String)> {
    let name = last(&change.from);
    let mut found = Vec::new();
    for (at, _) in text.match_indices(name) {
        let Some((range, new)) = mention(text, at..at + name.len(), change) else {
            continue;
        };
        if is_a_comment_or_a_string(structure, range.start) {
            found.push((range, new));
        }
    }
    found
}

/// Whether a place of a text is no code.
pub fn is_a_comment_or_a_string(structure: &Structure, at: usize) -> bool {
    if structure.nodes().is_empty() {
        return true; // a text without a structure is all words
    }
    let node = structure.around(&(at..at + 1));
    node.is_some_and(|node| {
        let kind = structure.nodes()[node].kind;
        kind.is_comment() || matches!(kind, Kind::String | Kind::Template)
    })
}

fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '_' | '-' | '$')
}

/// The path around the name of the file at `name`, when it is the one of the file.
fn mention(text: &str, name: Range<usize>, change: &Move) -> Option<(Range<usize>, String)> {
    let mut after = text[name.end..].chars();
    let next = after.next();
    let goes_on = match next {
        Some('.') => after.next().is_some_and(is_of_a_name),
        Some('/') => !change.is_directory,
        Some(letter) => is_of_a_name(letter),
        None => false,
    };
    if goes_on {
        return None;
    }
    let is_of_a_path = |letter: &(usize, char)| {
        is_of_a_name(letter.1) || matches!(letter.1, '/' | '.' | '@' | '~')
    };
    let before = text[..name.start].char_indices().rev();
    let start = before.take_while(is_of_a_path).last();
    let start = start.map_or(name.start, |(at, _)| at);
    let written = &text[start..name.end];
    let path = written.trim_start_matches("./").trim_start_matches('/');
    let start = name.end - path.len();
    if path == change.from {
        // The name of a directory of the root is a word like any other.
        let is_a_path = path.contains('/') || !change.is_directory || next == Some('/');
        return is_a_path.then(|| (start..name.end, change.to.clone()));
    }
    // By its end: only a new name in the same directory says what stands there then.
    let is_its_end = format!("/{}", change.from).ends_with(&format!("/{path}"));
    let is_renamed = directory(&change.from) == directory(&change.to);
    (is_its_end && is_renamed && !change.is_directory)
        .then(|| (name.clone(), last(&change.to).to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(language: &str, text: &str, from: &str, to: &str, is_directory: bool) -> String {
        let change = Move {
            from: from.into(),
            to: to.into(),
            is_directory,
        };
        let mut text = text.to_owned();
        let found = mentions(&Structure::of(language, &text), &text, &change);
        for (range, new) in found.into_iter().rev() {
            text.replace_range(range, &new);
        }
        text
    }

    #[test]
    fn n17_a_renamed_file_in_comments_and_strings() {
        let text = "// See user.ts, src/user.ts and ./src/user.ts.\nconst a = 'lib/user.ts';\n\
                    log(\"user.ts\", user.ts); /* user.tsx my-user.ts user.ts.map */\n";
        assert_eq!(
            changed("typescript", text, "src/user.ts", "src/client.ts", false),
            "// See client.ts, src/client.ts and ./src/client.ts.\nconst a = 'lib/user.ts';\n\
             log(\"client.ts\", user.ts); /* user.tsx my-user.ts user.ts.map */\n"
        );
    }

    /// The name stays, so only the path from the root says something else.
    #[test]
    fn n17_a_moved_file_in_a_text() {
        assert_eq!(
            changed(
                "markdown",
                "user.ts is /src/user.ts\n",
                "src/user.ts",
                "lib/user.ts",
                false
            ),
            "user.ts is /lib/user.ts\n"
        );
        let text = "user.ts is /src/user.ts\n";
        assert_eq!(
            changed("markdown", text, "src/user.ts", "lib/client.ts", false),
            "user.ts is /lib/client.ts\n",
            "nothing says where it is"
        );
    }

    #[test]
    fn n17_a_directory_is_spoken_of_by_its_path() {
        assert_eq!(
            changed(
                "plaintext",
                "src/lib, src/lib/a.ts, src/library, lib\n",
                "src/lib",
                "core",
                true
            ),
            "core, core/a.ts, src/library, lib\n"
        );
        assert_eq!(
            changed("plaintext", "The lib is in lib/a.ts\n", "lib", "core", true),
            "The lib is in core/a.ts\n"
        );
    }
}

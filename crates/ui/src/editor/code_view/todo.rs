//! The notes TODO and FIXME in the comments (E17, ED-108, docs/decisions/0180): the stripe at the right edge has a mark for
//! each. A text that is no code is a note as a whole.

use std::ops::Range;

use super::folding::folds::Change;
use crate::editor::{structure::Structure, text::count_line_feeds};

/// The words a note begins with, in any case: the ones the reference looks for.
const WORDS: [&str; 2] = ["todo", "fixme"];
/// More are of no use at an edge some hundred points high.
const MOST: usize = 2000;

/// A note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    /// From its word to the end of the line or of the comment.
    pub range: Range<usize>,
    /// Its line, from zero.
    pub line: usize,
    pub text: String,
}

/// The notes of a text, in their order: one for a line.
pub fn todos_of(structure: &Structure, language: &str, text: &str) -> Vec<Todo> {
    let mut todos = Vec::new();
    let mut near = (0, 0);
    let mut look_in = |part: Range<usize>| {
        let mut at = part.start;
        for line in text[part].split_inclusive('\n') {
            let start = at;
            at += line.len();
            if todos.len() == MOST {
                return;
            }
            let Some(word) = first_word(line) else {
                continue;
            };
            let note = line[word..].trim_end();
            let note = note.strip_suffix("*/").or(note.strip_suffix("-->"));
            let note = note.unwrap_or(line[word..].trim_end()).trim_end();
            let from = start + word;
            near.1 += count_line_feeds(&text.as_bytes()[near.0..from]);
            near.0 = from;
            todos.push(Todo {
                range: from..from + note.len(),
                line: near.1,
                text: note.to_owned(),
            });
        }
    };
    if language == "plaintext" {
        look_in(0..text.len());
        return todos;
    }
    let comments = structure.nodes().iter();
    for comment in comments.filter(|node| node.kind.is_comment()) {
        look_in(comment.range());
    }
    todos
}

/// Where the first of the words stands in a line, whole.
fn first_word(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let is_of_a_word = |at: usize| {
        let byte = bytes.get(at);
        byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || !byte.is_ascii())
    };
    (0..bytes.len()).find(|&at| {
        let begins = at == 0 || !is_of_a_word(at - 1);
        begins
            && WORDS.iter().any(|word| {
                let end = at + word.len();
                let found = bytes.get(at..end);
                found.is_some_and(|found| found.eq_ignore_ascii_case(word.as_bytes()))
                    && !is_of_a_word(end)
            })
    })
}

/// The text is another version: the notes behind the edit move with it until it is read again.
pub fn edited(todos: &mut Vec<Todo>, change: &Change) {
    let replaced = &change.replaced;
    todos.retain_mut(|todo| {
        if todo.range.start >= replaced.end {
            let moved = |at: usize| at + change.inserted - replaced.len();
            todo.range = moved(todo.range.start)..moved(todo.range.end);
            todo.line = todo.line.saturating_add_signed(change.lines);
            return true;
        }
        // The one that is being written stays.
        todo.range.start < replaced.start
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(language: &str, text: &str) -> Vec<(usize, String)> {
        let structure = Structure::of(language, text);
        let todos = todos_of(&structure, language, text).into_iter();
        todos
            .map(|todo| {
                assert_eq!(&text[todo.range.clone()], todo.text);
                (todo.line, todo.text)
            })
            .collect()
    }

    /// E17, ED-108: a note is a whole word in a comment, in any case, to the end of its line or of the comment.
    #[test]
    fn e17_ed108_the_notes_of_the_comments() {
        let text = "\
const todo = 'TODO no'; // TODO: one
/* a
 * fixme two */
// todos, mytodo, todo_a
// Todo three TODO four
";
        let expected = [
            (0, "TODO: one".to_owned()),
            (2, "fixme two".to_owned()),
            (4, "Todo three TODO four".to_owned()),
        ];
        assert_eq!(found("typescript", text), expected);
        let html = "<p>TODO</p>\n<!-- todo five -->";
        assert_eq!(found("html", html), [(1, "todo five".to_owned())]);
        assert_eq!(
            found("plaintext", "a\n - TODO six"),
            [(1, "TODO six".to_owned())]
        );
    }

    /// E17: an edit moves the notes behind it, and takes the one whose word it takes.
    #[test]
    fn e17_the_notes_move_with_the_text() {
        let text = "// TODO a\n// TODO b\n// TODO c\n";
        let mut todos = todos_of(&Structure::of("typescript", text), "typescript", text);
        edited(
            &mut todos,
            &Change {
                replaced: 11..15,
                inserted: 2,
                lines: 1,
            },
        );
        let left: Vec<_> = todos
            .iter()
            .map(|todo| (todo.range.start, todo.line))
            .collect();
        assert_eq!(left, [(3, 0), (21, 3)]);
    }
}

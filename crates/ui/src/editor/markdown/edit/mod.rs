//! Editing a Markdown text (L27, LG-078, ED-146, ED-147, docs/decisions/0208): the marks around words ([`marks`]), the lists
//! and the quotes ([`lists`]). Every rule is a function of the text and its carets that gives a
//! [`Change`](crate::editor::typing::change::Change), as the ones of `typing`; [`commands`] are what runs them, [`toolbar`]
//! is over what is chosen.

pub mod commands;
pub mod lists;
pub mod marks;
#[cfg(test)]
mod tests;
pub mod toolbar;

/// Whether a place is in a code between fences, where the signs of Markdown mean nothing.
pub fn is_in_a_code(text: &str, at: usize) -> bool {
    let mut fence: Option<&str> = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let words = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|it| words.starts_with(it));
        let end = start + line.len();
        // The line of a fence is a part of the code.
        let is_here = at < end || at == end && !line.ends_with('\n');
        if is_here {
            return fence.is_some() || mark.is_some();
        }
        match (fence, mark) {
            (Some(open), Some(mark)) if open == mark => fence = None,
            (None, Some(mark)) => fence = Some(mark),
            _ => {}
        }
        start = end;
    }
    fence.is_some()
}

#[cfg(test)]
mod of_a_code {
    use super::*;

    /// L27: a place in a code, on its fences too, and after it.
    #[test]
    fn l27_a_code_between_fences() {
        let text = "a\n```js\nb\n```\nc\n~~~\n```\nd";
        let is = |word: &str| is_in_a_code(text, text.find(word).unwrap());
        assert!(!is("a") && !is("c\n"));
        assert!(is("js") && is("b\n") && is("```\nc"));
        assert!(is("d") && is_in_a_code(text, text.len()));
        assert!(!is_in_a_code("", 0) && !is_in_a_code("a\n", 2));
    }
}

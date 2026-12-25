//! The code between fences, where the signs of Markdown mean nothing.

/// Goes over the lines of a text from its top.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fences {
    /// The sign of the fence that is open, and how many of them it has.
    open: Option<(char, usize)>,
}

/// A line after the signs of the quotes and of the items it begins with.
fn after_the_signs(line: &str) -> &str {
    let mut words = line;
    loop {
        words = words.trim_start_matches([' ', '\t', '>']);
        let digits = words.len()
            - words
                .trim_start_matches(|it: char| it.is_ascii_digit())
                .len();
        let signs: &[char] = if digits > 0 {
            &['.', ')']
        } else {
            &['-', '*', '+']
        };
        let rest = words[digits..].strip_prefix(signs);
        match rest.filter(|rest| rest.starts_with([' ', '\t'])) {
            Some(rest) => words = rest,
            None => return words,
        }
    }
}

impl Fences {
    /// Whether the next line is in a code; the line that opens one is not.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the next line belongs to a code; the lines of the fences do.
    pub fn has(&mut self, line: &str) -> bool {
        // The fence may be in a quote or in an item of a list, also on the line of its sign.
        let words = match self.open {
            Some(_) => line.trim_start_matches([' ', '\t', '>']),
            None => after_the_signs(line),
        };
        let sign = words
            .chars()
            .next()
            .filter(|sign| matches!(sign, '`' | '~'));
        let Some(sign) = sign else {
            return self.open.is_some();
        };
        let count = words.len() - words.trim_start_matches(sign).len();
        let rest = &words[count..];
        match self.open {
            Some((open, least)) => {
                if open == sign && count >= least && rest.trim().is_empty() {
                    self.open = None;
                }
                true
            }
            // "```a```" in a line is a word of it.
            None if count >= 3 && !(sign == '`' && rest.contains('`')) => {
                self.open = Some((sign, count));
                true
            }
            None => false,
        }
    }
}

/// Whether a place is in a code.
pub fn is_in_a_code(text: &str, at: usize) -> bool {
    let mut fences = Fences::default();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let is_code = fences.has(line.trim_end_matches(['\n', '\r']));
        start += line.len();
        if at < start || at == start && !line.ends_with('\n') {
            return is_code;
        }
    }
    fences.open.is_some()
}

#[cfg(test)]
mod tests {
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
        // A longer fence has a shorter one in it, and one line may have both.
        let text = "````\n```\na\n````\nb\n```c```\nd\n- ```\n  e\n  ```\nf";
        let is = |word: &str| is_in_a_code(text, text.find(word).unwrap());
        assert!(is("a") && is("e") && !is("b") && !is("d") && !is("f"));
    }
}

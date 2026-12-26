//! What a person asks an agent about the code at hand (L35, LG-125, LG-126, docs/decisions/0212): the requests that are there,
//! their own ones, and the words that go to Claude Code with a reference to the code.

use webcyclone_plugin_api::text::{Position, Range};

use crate::reference::reference;

/// What stands between the title of a request of the person and its words.
const PARTS: &str = "::";

/// A request that is there: the key of its title and its words. Where the code goes stands `{code}`.
pub struct Known {
    pub title: &'static str,
    pub words: &'static str,
}

/// In the order of the list.
pub const KNOWN: [Known; 6] = [
    Known {
        title: "requests.explain",
        words: "Explain this code: what it does, why it is written so, and what is easy to miss in it. Change nothing. {code}",
    },
    Known {
        title: "requests.find-problems",
        words: "Look for mistakes in this code: wrong results, missed cases, races, leaks. Name each with its line and an input that shows it. Change nothing. {code}",
    },
    Known {
        title: "requests.refactor",
        words: "Suggest how to make this code simpler without changing what it does. Show the change before you make it. {code}",
    },
    Known {
        title: "requests.document",
        words: "Write the documentation of this code in the style of the project. {code}",
    },
    Known {
        title: "requests.test",
        words: "Write unit tests for this code with the tools and in the style of the tests of the project, and run them. {code}",
    },
    Known {
        title: "requests.convert",
        words: "Rewrite this code in another language. Ask me first which one and where it goes. {code}",
    },
];

/// The title and the words of a request of the setting, `Review :: Review {code} as a security engineer`; without the title it
/// is the words.
pub fn own(written: &str) -> Option<(String, String)> {
    let (title, words) = written.split_once(PARTS).unwrap_or((written, written));
    let (title, words) = (title.trim(), words.trim());
    (!title.is_empty() && !words.is_empty()).then(|| (title.to_owned(), words.to_owned()))
}

/// The code that a request is about: the selected lines, else the line of the caret.
pub fn code_at(path: &str, selection: Range, caret: Position) -> String {
    let at = match selection.start == selection.end {
        // The line of the caret as a selection in it.
        true => Range::new(
            Position::new(caret.line, 0),
            Position::new(caret.line, u32::MAX),
        ),
        false => selection,
    };
    reference(path, at).trim_end().to_owned()
}

/// The words with the code in its place, or after them, on one line: what the person wrote in the setting may have breaks.
pub fn filled(words: &str, code: &str) -> String {
    let words = match words.contains("{code}") {
        true => words.replace("{code}", code),
        false => format!("{words} {code}"),
    };
    let words = words.split(|sign: char| sign.is_whitespace() || sign.is_control());
    let words = words.filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// Of a long output so many characters of its beginning and of its end are given: what failed is said at the end.
const FIRST: usize = 1500;
const LAST: usize = 4500;

/// The request to explain an output of the terminal (LG-126), on one line: `⏎` is where a line of it ends.
pub fn explain_output(output: &str) -> String {
    let lines = output.lines().map(str::trim_end);
    let lines: Vec<String> = lines
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.chars().filter(|sign| !sign.is_control()).collect())
        .collect();
    let said = lines.join(" ⏎ ");
    let count = said.chars().count();
    let said = match count > FIRST + LAST {
        true => {
            let first: String = said.chars().take(FIRST).collect();
            let last: String = said.chars().skip(count - LAST).collect();
            format!("{first} … (the middle is left out) … {last}")
        }
        false => said,
    };
    format!(
        "Explain this output of the terminal, and how to fix what failed in it. ⏎ stands for the end of a line: {said}"
    )
}

/// The request to fix a problem that the editor shows.
pub fn fix(problem: &str, code: &str) -> String {
    filled(
        &format!("Fix this problem, and say what caused it: {problem} {{code}}"),
        code,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l35_lg125_the_words_of_a_request() {
        let caret = Position::new(4, 7);
        let here = code_at("src/a.ts", Range::at(caret), caret);
        assert_eq!(here, "@src/a.ts#L5", "the line of the caret");
        let lines = Range::new(Position::new(1, 0), Position::new(3, 0));
        let code = code_at("src/a.ts", lines, Position::new(3, 0));
        assert_eq!(code, "@src/a.ts#L2-3");
        assert_eq!(
            filled("Explain {code} to me", &code),
            "Explain @src/a.ts#L2-3 to me"
        );
        assert_eq!(filled("Explain\n it", &code), "Explain it @src/a.ts#L2-3");
        for known in KNOWN {
            assert!(known.words.contains("{code}"), "{}", known.title);
        }
    }

    #[test]
    fn l35_lg125_the_requests_of_the_person() {
        let own = |written: &str| super::own(written);
        let review = ("Review".to_owned(), "Review {code} as a reader".to_owned());
        assert_eq!(own("Review :: Review {code} as a reader"), Some(review));
        assert_eq!(
            own("Count it"),
            Some(("Count it".into(), "Count it".into()))
        );
        for nothing in ["", "  ", "Title ::", ":: words"] {
            assert_eq!(own(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn l35_lg126_an_output_to_explain() {
        let said = explain_output("$ npm test\r\n\n\u{1b}[31mFAIL\tsum.test.ts  \n  expected 2\n");
        assert!(
            said.ends_with(": $ npm test ⏎ [31mFAILsum.test.ts ⏎   expected 2"),
            "{said}"
        );
        assert!(!said.contains(['\n', '\r', '\u{1b}']));
        let long = format!("begins\n{}\nends", "строка\n".repeat(4000));
        let cut = explain_output(&long);
        assert!(cut.contains(": begins ⏎ строка") && cut.ends_with("строка ⏎ ends"));
        assert!(cut.contains("the middle is left out") && cut.chars().count() < FIRST + LAST + 250);
    }

    #[test]
    fn l35_lg126_a_problem_to_fix() {
        let words = fix("Cannot find name 'a'.\n  Did you mean 'b'?", "@src/a.ts#L5");
        let expected = "Fix this problem, and say what caused it: Cannot find name 'a'. Did you mean 'b'? @src/a.ts#L5";
        assert_eq!(words, expected);
    }
}

//! The files `.env` (L24, LG-070, docs/decisions/0207): their names with the places of them, what is wrong, and the places of
//! a code that ask for a variable.

use std::ops::Range;

use super::{Problem, Wrong};

/// A variable of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub range: Range<usize>,
    /// Without its quotes.
    pub value: Range<usize>,
}

fn is_of_a_name(sign: char) -> bool {
    sign.is_ascii_alphanumeric() || matches!(sign, '_' | '.' | '-')
}

/// The variables in their order, and the lines that are none.
pub fn parse(text: &str) -> (Vec<Variable>, Vec<Problem>) {
    let mut found: Vec<Variable> = Vec::new();
    let mut problems = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |feed| at + feed);
        let line = &text[at..end];
        let own = line.trim_start();
        let start = at + (line.len() - own.len());
        at = end + 1;
        if own.trim().is_empty() || own.starts_with('#') {
            continue;
        }
        // For a shell that reads the file.
        let of_a_shell = own.strip_prefix("export ").map(str::trim_start);
        let own = of_a_shell.unwrap_or(own);
        let start = start + (text[start..end].len() - own.len());
        let name = own.find(|sign| !is_of_a_name(sign)).unwrap_or(own.len());
        let rest = own[name..].trim_start();
        if name == 0 || !rest.starts_with('=') {
            let range = start..start + own.trim_end().len();
            let wrong = Wrong::NoColon;
            problems.push(Problem { range, wrong });
            continue;
        }
        let value = &rest[1..];
        let blanks = value.len() - value.trim_start().len();
        let from = end - value.len() + blanks;
        let quote = text[from..].chars().next();
        let quote = quote.filter(|sign| matches!(sign, '"' | '\'' | '`'));
        let value = match quote {
            // A text in quotes may go on over lines.
            Some(quote) => {
                let inside = from + 1;
                let close = closing(&text[inside..], quote).map(|close| inside + close);
                if let Some(close) = close {
                    let end = text[close..].find('\n');
                    at = end.map_or(text.len(), |feed| close + feed + 1);
                }
                inside..close.unwrap_or(end)
            }
            None => {
                let value = &text[from..end];
                let value = value.split(" #").next().unwrap_or(value).trim_end();
                from..from + value.len()
            }
        };
        let range = start..start + name;
        let name = own[..name].to_owned();
        if found.iter().any(|known| known.name == name) {
            problems.push(Problem {
                range: range.clone(),
                wrong: Wrong::SameKey(name.clone()),
            });
        }
        found.push(Variable { name, range, value });
    }
    (found, problems)
}

fn closing(text: &str, quote: char) -> Option<usize> {
    let mut is_escaped = false;
    text.char_indices().find_map(|(at, sign)| {
        let is_the_end = sign == quote && !is_escaped;
        is_escaped = sign == '\\' && !is_escaped;
        is_the_end.then_some(at)
    })
}

/// What stands before the name of a variable in a code.
const HOLDERS: [&str; 2] = ["process.env.", "import.meta.env."];

/// Whether the name of a variable begins at a byte of a code: `process.env.|`.
pub fn begins_at(code: &str, at: usize) -> bool {
    let before = &code[..at];
    HOLDERS.iter().any(|holder| {
        let rest = before.strip_suffix(holder);
        let is_a_part = |sign: char| sign.is_alphanumeric() || matches!(sign, '_' | '$' | '.');
        rest.is_some_and(|rest| !rest.ends_with(is_a_part))
    })
}

/// The name of a variable at a byte of a code: `process.env.NAME`, `process.env["NAME"]`.
pub fn name_in_code(code: &str, at: usize) -> Option<Range<usize>> {
    let is_of_it = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    let start = code[..at].rfind(|sign| !is_of_it(sign)).map_or(0, |sign| {
        sign + code[sign..].chars().next().map_or(0, char::len_utf8)
    });
    let end = code[at..]
        .find(|sign| !is_of_it(sign))
        .map_or(code.len(), |end| at + end);
    let is_in_brackets = || {
        let before = code[..start].strip_suffix(['"', '\'', '`']);
        let before = before.and_then(|before| before.strip_suffix('['));
        // The bracket stands where the dot would.
        before.is_some_and(|before| {
            let line = before.rfind('\n').map_or(0, |feed| feed + 1);
            let dotted = format!("{}.", &before[line..]);
            begins_at(&dotted, dotted.len())
        })
    };
    (start < end && (begins_at(code, start) || is_in_brackets())).then_some(start..end)
}

/// The variables of the file itself: `${NAME}` and `$NAME` in a value; the name at a byte, or the empty place of one.
pub fn name_in_a_value(text: &str, at: usize) -> Option<Range<usize>> {
    let is_of_it = |sign: char| sign.is_ascii_alphanumeric() || sign == '_';
    let start = text[..at]
        .rfind(|sign| !is_of_it(sign))
        .map(|sign| sign + text[sign..].chars().next().map_or(0, char::len_utf8))?;
    let end = text[at..]
        .find(|sign| !is_of_it(sign))
        .map_or(text.len(), |end| at + end);
    let before = &text[..start];
    (before.ends_with("${") || before.ends_with('$')).then_some(start..end)
}

/// Whether a file is one of variables by its name.
pub fn is_one(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name == ".env" || name.starts_with(".env.")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LG-070: the names and the values, also of a file for a shell and of a text over lines.
    #[test]
    fn l24_lg070_a_file_has_its_variables() {
        let text = "# One\nA=1\n export B = \"two # 2\" # c\nC='x\ny'\nD=three # d\nE=\nF.g-h=http://a#b\nA=4\nwrong\n=x\n";
        let (found, problems) = parse(text);
        let found: Vec<_> = found
            .iter()
            .map(|one| (one.name.as_str(), &text[one.value.clone()]))
            .collect();
        assert_eq!(
            found,
            [
                ("A", "1"),
                ("B", "two # 2"),
                ("C", "x\ny"),
                ("D", "three"),
                ("E", ""),
                ("F.g-h", "http://a#b"),
                ("A", "4"),
            ]
        );
        let problems: Vec<_> = problems
            .into_iter()
            .map(|problem| (&text[problem.range], problem.wrong))
            .collect();
        assert_eq!(
            problems,
            [
                ("A", Wrong::SameKey("A".into())),
                ("wrong", Wrong::NoColon),
                ("=x", Wrong::NoColon),
            ]
        );
        assert_eq!(
            parse("A=\"open\nB=1").0.len(),
            2,
            "a quote without its pair"
        );
    }

    #[test]
    fn l24_lg070_the_names_of_the_files() {
        for (path, expected) in [
            (".env", true),
            ("api/.env.staging.local", true),
            ("api\\.env", true),
            (".envrc", false),
            (".environment", false),
            ("shop.env", false),
            (".env/a.txt", false),
        ] {
            assert_eq!(is_one(path), expected, "{path}");
        }
    }

    #[test]
    fn l24_lg070_the_places_of_a_code_that_ask_for_a_variable() {
        let name = |marked: &str| {
            let at = marked.find('|').unwrap();
            let code = marked.replacen('|', "", 1);
            name_in_code(&code, at).map(|range| code[range].to_owned())
        };
        let of = |name: &str| Some(name.to_owned());
        assert_eq!(name("a(process.env.PO|RT)"), of("PORT"));
        assert_eq!(name("import.meta.env.VITE_A|"), of("VITE_A"));
        assert_eq!(name("process.env['PO|RT']"), of("PORT"));
        assert_eq!(name("process.env[\"PORT|\"]"), of("PORT"));
        for other in [
            "my.process.env.A|",
            "process.env|",
            "env.A|",
            "x['A|']",
            "process.env.|",
            "A|",
        ] {
            assert_eq!(name(other), None, "{other}");
        }
        assert!(begins_at("é = process.env.", 17));
        assert!(!begins_at("preprocess.env.", 15));
        let text = "A=1\nB=${A}$A x";
        let at = text.find("{A").unwrap() + 1;
        assert_eq!(name_in_a_value(text, at), Some(at..at + 1));
        assert_eq!(name_in_a_value(text, text.len()), None);
        assert_eq!(name_in_a_value("B=${", 4), Some(4..4));
        assert!(is_one("api/.env") && is_one(".env.local") && !is_one("a.env.ts"));
    }
}

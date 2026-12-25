//! The documentation of a function (E29, docs/decisions/0178): `/**` and Enter make a stub with its parameters, Enter in a
//! comment goes on with a star, Fix Doc Comment adds the tags that are missing and takes away the ones of parameters that
//! are gone (L18, LG-025).

use std::ops::Range;

use rune::Caret;

use super::{
    change::{Change, Edit, indentation, indentation_at, line_end, line_start},
    grammar::{self, Signature},
    scan::{self, Code, Family, Kind, Place},
};

/// The languages whose files say the types in the documentation.
fn is_without_types(language: &str) -> bool {
    matches!(language, "javascript" | "javascriptreact")
}

/// The tags of a signature: its parameters and what it returns.
fn tags(signature: &Signature, language: &str) -> Vec<String> {
    let parameters = signature
        .parameters
        .iter()
        .map(|name| format!("@param {name}"));
    let returns = signature.returns.then(|| match is_without_types(language) {
        true => "@returns {*}".to_owned(),
        false => "@returns".to_owned(),
    });
    parameters.chain(returns).collect()
}

/// The function that is declared right after the token `comment`.
fn documented(code: &Code<'_>, comment: usize) -> Option<Signature> {
    let around = code.tokens[comment].parent();
    let next = (comment + 1..code.tokens.len()).find(|&token| !code.tokens[token].is_comment())?;
    let is_beside = code.tokens[next].parent() == around;
    is_beside.then(|| grammar::signature(code, next)).flatten()
}

/// Whether a comment that has its end took the one of a comment below: `/**` that was just typed before another one.
fn is_open(code: &Code<'_>, comment: usize) -> bool {
    let token = &code.tokens[comment];
    !token.is_closed() || code.text[token.inside()].contains("/*")
}

/// What Enter does in a comment; `None`: what it does elsewhere.
pub fn enter(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    let at = caret.focus;
    let line = line_start(text, at)..line_end(text, at);
    let before = &text[line.start..at];
    // Seldom a comment: the code is not read for each Enter.
    let may_be_one = ["//", "*"].iter().any(|mark| before.contains(mark));
    if !caret.is_empty() || !may_be_one {
        return None;
    }
    let place = Place::of(text, language, at);
    let code = place.code(text, at..at, scan::NEAR)?;
    let after = text[at..line.end].trim();
    if let Some((comment, mark)) = opened_before(&code, at, before)
        // `/** */` is whole, but has nothing yet.
        && (after.is_empty() && is_open(&code, comment) || after == "*/")
    {
        let rest = code.tokens[comment].start + mark.len()..line.end;
        return Some(stub(text, &code, comment, rest, place.language));
    }
    let Some(comment) = code.word_place(at) else {
        return after_the_end(text, &code, at, before);
    };
    let token = &code.tokens[comment];
    let deep = indentation_at(text, token.start);
    let rest = &text[at..line.end];
    let blanks = rest.len() - rest.trim_start().len();
    let goes_on = |new: String, caret: usize| Some(Change::one(at..at + blanks, new, at + caret));
    match token.kind {
        // A comment that is cut in two stays one; at its end a new line is code.
        Kind::LineComment if !after.is_empty() => {
            let words = text[token.start..].trim_start_matches('/');
            let mark = &text[token.start..text.len() - words.len()];
            let new = format!("\n{deep}{mark} ");
            let caret = new.len();
            (at >= token.start + mark.len()).then(|| goes_on(new, caret))?
        }
        Kind::BlockComment if token.start >= line.start => {
            let new = format!("\n{deep} * ");
            let caret = new.len();
            // `/** a| */` goes on three lines.
            let end = if after.starts_with("*/") { "\n" } else { "" };
            let deep = if end.is_empty() {
                String::new()
            } else {
                format!("{deep} ")
            };
            goes_on(format!("{new}{end}{deep}"), caret)
        }
        Kind::BlockComment if before.trim_start().starts_with('*') => {
            // Before the end of the comment there is no star of ours: `*/` has its own.
            let star = if after.starts_with("*/") { "" } else { "* " };
            let new = format!("\n{}{star}", indentation(before));
            let caret = new.len();
            goes_on(new, caret)
        }
        _ => None,
    }
}

/// The comment that starts right before the place and has nothing yet, with its mark: `/**` or `/*`.
fn opened_before(code: &Code<'_>, at: usize, before: &str) -> Option<(usize, &'static str)> {
    let words = before.trim_end();
    let mark = ["/**", "/*"]
        .into_iter()
        .find(|mark| words.ends_with(mark))?;
    let start = at - (before.len() - words.len()) - mark.len();
    let token = code.first_from(start);
    let found = code.tokens.get(token)?;
    (found.start == start && found.kind == Kind::BlockComment).then_some((token, mark))
}

/// The line after `*/` is as deep as the comment, not as its last line.
fn after_the_end(text: &str, code: &Code<'_>, at: usize, before: &str) -> Option<Change> {
    let words = before.trim();
    if !words.ends_with("*/") || !words.starts_with('*') {
        return None;
    }
    let comment = code.first_from(at).checked_sub(1)?;
    let token = &code.tokens[comment];
    let is_its_end = token.kind == Kind::BlockComment && token.end <= at && token.is_closed();
    is_its_end.then(|| {
        let new = format!("\n{}", indentation_at(text, token.start));
        let caret = at + new.len();
        Change::one(at..at, new, caret)
    })
}

/// The stub of the comment that was opened, with the tags of the function after it when it is a documentation. `rest`: from
/// its mark to the end of the line.
fn stub(text: &str, code: &Code<'_>, comment: usize, rest: Range<usize>, language: &str) -> Change {
    let start = code.tokens[comment].start;
    let deep = indentation_at(text, start);
    let is_a_documentation = rest.start - start == 3 && code.family.is_script();
    let signature = is_a_documentation
        .then(|| signature_below(text, code, start, rest.end))
        .flatten();
    let mut new = format!("\n{deep} * ");
    let caret = rest.start + new.len();
    for tag in signature.iter().flat_map(|found| tags(found, language)) {
        new.push_str(&format!("\n{deep} * {tag}"));
    }
    new.push_str(&format!("\n{deep} */"));
    Change::one(rest, new, caret)
}

/// The function that starts after `below`, read with the code before the comment at `start` around it.
fn signature_below(text: &str, code: &Code<'_>, start: usize, below: usize) -> Option<Signature> {
    // The same text without the comment: blanks of the same length keep every place.
    let from = code.window.start;
    let window = scan::window(text, below..below, scan::NEAR);
    let end = window.end.max(below);
    let without = format!(
        "{}{}{}",
        &text[from..start],
        " ".repeat(below - start),
        &text[below..end]
    );
    let code = scan::scan(&without, 0..without.len(), code.family);
    let first = (code.first_from(below - from)..code.tokens.len())
        .find(|&token| !code.tokens[token].is_comment())?;
    // Another comment is between: that one is its documentation.
    let has_its_own = code.tokens[..first]
        .last()
        .is_some_and(|token| token.kind == Kind::BlockComment && token.start >= below - from);
    (!has_its_own)
        .then(|| grammar::signature(&code, first))
        .flatten()
}

/// The documentation of a function that a refactoring writes (N47), its lines behind `deep`; `None`: there is nothing to
/// say.
pub fn written(
    parameters: Vec<String>,
    returns: bool,
    language: &str,
    deep: &str,
) -> Option<String> {
    let signature = Signature {
        parameters,
        has_patterns: false,
        returns,
        range: 0..0,
    };
    let tags = tags(&signature, language).into_iter();
    let tags: String = tags.map(|tag| format!("\n{deep} * {tag}")).collect();
    (!tags.is_empty()).then(|| format!("/**{tags}\n{deep} */"))
}

/// Fix Doc Comment: the tags the documentation of the function around the caret lacks, each in its place, without the ones of
/// parameters that the function has no more; a function without documentation gets the whole of it. `None`: no function is there.
pub fn fix(text: &str, caret: &Caret, language: &str) -> Option<Change> {
    completed(text, caret.focus, language, None)
}

/// The edits of [`fix`] for a function that gets one more parameter at its end (N47).
pub fn with_a_parameter(text: &str, at: usize, language: &str, name: &str) -> Option<Vec<Edit>> {
    completed(text, at, language, Some(name)).map(|change| change.edits)
}

fn completed(text: &str, at: usize, language: &str, more: Option<&str>) -> Option<Change> {
    let place = Place::of(text, language, at);
    let code = place.code(text, at..at, scan::FAR)?;
    if !matches!(code.family, Family::Script { .. }) {
        return None;
    }
    let (comment, mut signature) = function_at(&code, at)?;
    signature.parameters.extend(more.map(str::to_owned));
    let wanted = tags(&signature, place.language);
    let Some(comment) = comment else {
        let start = line_start(text, signature.range.start);
        let deep = indentation_at(text, start);
        let mut new = format!("{deep}/**");
        if more.is_none() {
            new.push_str(&format!("\n{deep} * "));
        }
        let caret = start + new.len();
        wanted
            .iter()
            .for_each(|tag| new.push_str(&format!("\n{deep} * {tag}")));
        new.push_str(&format!("\n{deep} */\n"));
        return Some(Change::one(start..start, new, caret));
    };
    let token = &code.tokens[comment];
    let words = &text[token.inside()];
    let deep = indentation_at(text, token.start);
    // The lines of the comment as they are, then the tags that are missing among them.
    let is_on_a_line = !words.contains('\n');
    let mut lines: Vec<String> = match is_on_a_line {
        true => {
            let words = words.trim_start_matches('*').trim();
            vec![format!("{deep} * {words}").trim_end().to_owned()]
        }
        false => {
            let mut lines: Vec<String> = words.split('\n').skip(1).map(str::to_owned).collect();
            // Before `*/` there are blanks, seldom words.
            lines.pop_if(|last| last.trim().is_empty());
            lines
        }
    };
    let before = lines.len();
    // The name of a parameter that is taken apart is the one of its documentation alone: nobody knows it here.
    if more.is_none() && !signature.has_patterns {
        without_the_gone(&mut lines, &wanted);
    }
    let is_shorter = lines.len() < before;
    let mut added = 0;
    let mut place = None;
    for tag in &wanted {
        let found = lines.iter().position(|line| is_tag(line, tag));
        match found {
            Some(found) => place = Some(end_of_the_tag(&lines, found)),
            None => {
                let to = match (place, tag.starts_with("@returns")) {
                    (Some(place), false) => place,
                    // Before the first tag that is another one, or after everything.
                    (None, false) => lines
                        .iter()
                        .position(|line| tag_of(line).is_some())
                        .unwrap_or(lines.len()),
                    (_, true) => {
                        let last = lines
                            .iter()
                            .rposition(|line| tag_of(line) == Some("@param"));
                        last.map_or(lines.len(), |last| end_of_the_tag(&lines, last))
                    }
                };
                lines.insert(to, format!("{deep} * {tag}"));
                place = Some(to + 1);
                added += 1;
            }
        }
    }
    if added == 0 && !is_shorter {
        return Some(Change::default());
    }
    let first = text[token.start..].lines().next().unwrap_or("/**");
    let first = if is_on_a_line { "/**" } else { first };
    let new = format!("{first}\n{}\n{deep} */", lines.join("\n"));
    Some(Change::new(vec![(token.range(), new)], None))
}

/// Takes away the tags of parameters that are not among the wanted ones, with all their lines.
fn without_the_gone(lines: &mut Vec<String>, wanted: &[String]) {
    let mut at = 0;
    while at < lines.len() {
        let is_of_a_parameter = matches!(tag_of(&lines[at]), Some("@param" | "@arg" | "@argument"));
        let is_wanted = || wanted.iter().any(|tag| is_tag(&lines[at], tag));
        match is_of_a_parameter && !is_wanted() {
            true => {
                let end = end_of_the_tag(lines, at);
                lines.drain(at..end);
            }
            false => at += 1,
        }
    }
}

/// The tag a line of a comment starts with: `@param`.
fn tag_of(line: &str) -> Option<&str> {
    let words = line.trim_start().trim_start_matches('*').trim_start();
    words
        .starts_with('@')
        .then(|| words.split_whitespace().next())
        .flatten()
}

/// Whether a line of a comment has this tag: `@param {string} [a] - what` is the one of `a`.
fn is_tag(line: &str, wanted: &str) -> bool {
    let Some(tag) = tag_of(line) else {
        return false;
    };
    if wanted.starts_with("@returns") {
        return matches!(tag, "@returns" | "@return");
    }
    if !matches!(tag, "@param" | "@arg" | "@argument") {
        return false;
    }
    let Some((_, words)) = line.split_once(tag) else {
        return false;
    };
    let mut words = words.trim_start();
    // The type may have braces in it.
    if words.starts_with('{') {
        let mut depth = 0_i32;
        let end = words.char_indices().find(|(_, one)| {
            depth += i32::from(*one == '{') - i32::from(*one == '}');
            depth == 0
        });
        words = end.map_or("", |(end, _)| words[end + 1..].trim_start());
    }
    let name = words.trim_start_matches('[');
    let end = name.find(|one: char| !(one.is_alphanumeric() || matches!(one, '_' | '$')));
    wanted.strip_prefix("@param ") == Some(&name[..end.unwrap_or(name.len())])
}

/// The line after the ones of a tag, which may have words on several.
fn end_of_the_tag(lines: &[String], tag: usize) -> usize {
    let is_its_own = |line: &String| {
        let words = line.trim().trim_start_matches('*').trim();
        !words.is_empty() && !words.starts_with('@')
    };
    let more = lines[tag + 1..]
        .iter()
        .take_while(|line| is_its_own(line))
        .count();
    tag + 1 + more
}

/// The function a place is at, and the token of its documentation: the one the comment around the place is of, or the
/// nearest around the place.
fn function_at(code: &Code<'_>, at: usize) -> Option<(Option<usize>, Signature)> {
    let is_documentation = |token: usize| {
        code.tokens[token].kind == Kind::BlockComment
            && code.tokens[token].is_closed()
            && code.text_of(token).starts_with("/**")
    };
    let here = code.first_from(at + 1).checked_sub(1);
    if let Some(comment) =
        here.filter(|&token| is_documentation(token) && code.tokens[token].end >= at)
    {
        return Some((Some(comment), documented(code, comment)?));
    }
    // The statement of the caret in its bracket, then the one that bracket is in, and so on.
    let line = line_start(code.text, at) + indentation_at(code.text, at).len();
    let mut around = code.bracket_around(at.max(line));
    let mut token = code.first_from(at.max(line));
    loop {
        let near = around.unwrap_or(token.min(code.tokens.len()));
        let level = code.children(around, near);
        let is_before = |&&child: &&usize| code.tokens[child].start <= at.max(line);
        let last = level.iter().take_while(is_before).last().copied();
        if let Some(last) = last.filter(|&last| !code.tokens[last].is_comment()) {
            let by_comma = around.is_some_and(|open| {
                code.tokens[open].kind == Kind::Open(b'{')
                    && grammar::holder(code, open) == grammar::Holder::Object
            });
            let first = grammar::statement_start(code, last, by_comma);
            let signature = grammar::signature(code, first)
                .filter(|found| line_end(code.text, found.range.end) >= at);
            if let Some(signature) = signature {
                let before = first
                    .checked_sub(1)
                    .filter(|&token| is_documentation(token));
                return Some((before, signature));
            }
        }
        let open = around?;
        token = open;
        around = code.tokens[open].parent();
    }
}

#[cfg(test)]
mod tests {
    use super::super::change::marked;
    use super::*;

    /// Presses Enter where the comments have something to say; elsewhere nothing changes.
    fn press(marked: &str, language: &str) -> String {
        marked::run(marked, |text, carets| {
            enter(text, &carets[0], language).unwrap_or_default()
        })
    }

    fn ts(marked: &str) -> String {
        press(marked, "typescript")
    }

    /// E29: `/**` and Enter over a function make a stub with its parameters and what it returns, with a type in JavaScript.
    #[test]
    fn e29_a_stub_has_the_tags_of_the_function() {
        assert_eq!(
            ts("/**‸\nfunction f(a, b: string): number {}"),
            "/**\n * ‸\n * @param a\n * @param b\n * @returns\n */\nfunction f(a, b: string): number {}"
        );
        assert_eq!(
            press("/**‸\nconst f = a => a;", "javascript"),
            "/**\n * ‸\n * @param a\n * @returns {*}\n */\nconst f = a => a;"
        );
        assert_eq!(
            ts("class A {\n  /**‸\n  f(a) { return a; }\n}"),
            "class A {\n  /**\n   * ‸\n   * @param a\n   * @returns\n   */\n  f(a) { return a; }\n}"
        );
        assert_eq!(ts("/**‸\nconst a = 1;"), "/**\n * ‸\n */\nconst a = 1;");
        assert_eq!(ts("/** ‸*/\nconst a = 1;"), "/**\n * ‸\n */\nconst a = 1;");
        assert_eq!(ts("  /*‸\nf(a)"), "  /*\n   * ‸\n   */\nf(a)");
    }

    /// E29: a comment below does not lend its end to the one that was just opened, and keeps its function.
    #[test]
    fn e29_a_comment_below_is_another_one() {
        assert_eq!(
            ts("/**‸\nfunction f(a) {}\n/** b */\nfunction g() {}"),
            "/**\n * ‸\n * @param a\n */\nfunction f(a) {}\n/** b */\nfunction g() {}"
        );
        assert_eq!(
            ts("/**‸\n/** b */\nfunction g(a) {}"),
            "/**\n * ‸\n */\n/** b */\nfunction g(a) {}"
        );
        assert_eq!(ts("/**‸\n * b\n */"), "/**\n * ‸\n * b\n */", "it is whole");
    }

    /// E29: Enter in a comment goes on with a star or with the slashes; after its end the line is as deep as the comment.
    #[test]
    fn e29_enter_goes_on_with_the_comment() {
        assert_eq!(ts("/**\n * a‸ b\n */"), "/**\n * a\n * ‸b\n */");
        assert_eq!(ts("  /** a‸\n   */"), "  /** a\n   * ‸\n   */");
        assert_eq!(ts("/** a‸ */"), "/** a\n * ‸\n */");
        assert_eq!(ts("/**\n * a‸ */"), "/**\n * a\n ‸*/");
        assert_eq!(ts("  /**\n   * a\n   */‸\n"), "  /**\n   * a\n   */\n  ‸\n");
        assert_eq!(ts("/* a\n  b‸\n*/"), "/* a\n  b‸\n*/", "it has no stars");
        assert_eq!(ts("  // a‸ b"), "  // a\n  // ‸b");
        assert_eq!(ts("  /// a‸ b"), "  /// a\n  /// ‸b");
        assert_eq!(ts("// a‸"), "// a‸");
        assert_eq!(ts("a * ‸b"), "a * ‸b");
        assert_eq!(ts("'/*‸'"), "'/*‸'");
    }

    fn fixed(marked: &str, language: &str) -> Option<String> {
        let (text, carets) = marked::read(marked);
        let change = fix(&text, &carets[0], language)?;
        Some(super::super::change::edited(&text, &change.edits))
    }

    /// E29: Fix Doc Comment adds the tags that are missing, each after its neighbour, and keeps what is there.
    #[test]
    fn e29_fix_doc_comment_adds_what_is_missing() {
        assert_eq!(
            fixed("/**\n * F.\n */\nfunction f(a, b‸) {}", "typescript").as_deref(),
            Some("/**\n * F.\n * @param a\n * @param b\n */\nfunction f(a, b) {}"),
            "in their order"
        );
        assert_eq!(
            fixed("‸/** F. */\nfunction f(a) {}", "typescript").as_deref(),
            Some("/**\n * F.\n * @param a\n */\nfunction f(a) {}"),
            "right before the comment"
        );
        assert_eq!(
            fixed("/**\n * F.\n * @param {A} [b] - it\n *   goes on\n * @throws C\n */\nfunction f(a, b, c‸) { return 1; }", "typescript").as_deref(),
            Some("/**\n * F.\n * @param a\n * @param {A} [b] - it\n *   goes on\n * @param c\n * @returns\n * @throws C\n */\nfunction f(a, b, c) { return 1; }")
        );
        assert_eq!(
            fixed("/** F‸. */\nfunction f(a) {}", "typescript").as_deref(),
            Some("/**\n * F.\n * @param a\n */\nfunction f(a) {}")
        );
        let whole = "/**\n * @param a\n * @return b\n */\nfunction f(a) { ‸return a; }";
        let (text, _) = marked::read(whole);
        assert_eq!(fixed(whole, "typescript"), Some(text), "nothing is missing");
    }

    /// E29: a function without documentation gets it, the one around the caret; elsewhere there is nothing to fix.
    #[test]
    fn e29_fix_doc_comment_makes_one_for_the_function_around() {
        assert_eq!(
            fixed(
                "class A {\n  f(a) {\n    if (a) {\n      b(‸);\n    }\n  }\n}",
                "javascript"
            )
            .as_deref(),
            Some(
                "class A {\n  /**\n   * \n   * @param a\n   */\n  f(a) {\n    if (a) {\n      b();\n    }\n  }\n}"
            )
        );
        assert_eq!(fixed("const a = 1;‸", "typescript"), None);
        assert_eq!(fixed("a {‸}", "css"), None);
    }
}

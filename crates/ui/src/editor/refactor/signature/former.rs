//! A signature that the person changes in the text itself (N49, NV-149, docs/decisions/0187): what it was before, as long as
//! nothing but the head of the function is edited. The calls can follow it then: ⌥↩ offers that.

use std::{ops::Range, sync::Arc};

use super::{
    Function,
    change::{Change, followed, signature_of},
    function_at,
};
use crate::editor::{
    refactor::code::Code,
    syntax::{Id, Role},
};

/// A longer edit, or a longer way between two edits, is not in the head of one function.
const LONGEST: usize = 4_000;

/// The text before the first edit of a row of them, and what they changed.
#[derive(Clone, Debug)]
pub struct Former {
    text: Arc<str>,
    was: Range<usize>,
    now: Range<usize>,
}

/// What a tab remembers of its edits.
#[derive(Default)]
pub struct Watched {
    /// The text of the last version.
    last: Option<Arc<str>>,
    former: Option<Former>,
}

impl Watched {
    /// The text of the tab is another one: `replaced` of the one before it gave place to so many new bytes. `saved` is the
    /// text of the file, which a tab begins with. Every key comes here: nothing is read of the text but what lies between
    /// this edit and the ones before it.
    pub fn edited(
        &mut self,
        text: &Arc<str>,
        saved: &Arc<str>,
        replaced: Range<usize>,
        inserted: usize,
    ) {
        let before = self.last.replace(text.clone());
        let before = before.unwrap_or_else(|| saved.clone());
        let is_known =
            replaced.end <= before.len() && before.len() - replaced.len() + inserted == text.len();
        if !is_known || replaced.len().max(inserted) > LONGEST {
            self.former = None;
            return;
        }
        let former = self.former.take();
        self.former = Some(match former {
            Some(former) if is_near(&before, &former.now, &replaced) => {
                former.with(replaced, inserted)
            }
            _ => Former {
                now: replaced.start..replaced.start + inserted,
                was: replaced,
                text: before,
            },
        });
    }

    pub fn former(&self) -> Option<&Former> {
        self.former.as_ref()
    }

    /// The calls follow already.
    pub fn is_done(&mut self) {
        self.former = None;
    }
}

/// Whether two places of a text may be in the head of one function.
fn is_near(text: &str, one: &Range<usize>, other: &Range<usize>) -> bool {
    let between = one.end.min(other.end)..one.start.max(other.start);
    between.is_empty()
        || between.len() <= LONGEST && text.get(between).is_some_and(may_be_in_a_head)
}

/// A head has braces in its types and patterns only, and nothing ends in it.
fn may_be_in_a_head(between: &str) -> bool {
    let mut depth = 0_usize;
    let mut last = None;
    for letter in between.chars().filter(|letter| !letter.is_whitespace()) {
        match letter {
            '{' if last.is_some_and(|last| "(,:<|&[={;".contains(last)) => depth += 1,
            '{' => return false,
            '}' => depth = depth.saturating_sub(1),
            ';' if depth == 0 => return false,
            _ => {}
        }
        last = Some(letter);
    }
    true
}

impl Former {
    /// With one more edit of the text of now.
    fn with(self, replaced: Range<usize>, inserted: usize) -> Self {
        let Self { text, was, now } = self;
        let start = now.start.min(replaced.start);
        let end = now.end.max(replaced.end);
        Self {
            text,
            was: was.start - (now.start - start)..was.end + (end - now.end),
            now: start..end - replaced.len() + inserted,
        }
    }

    /// The function whose head is at the caret and what the person changed in its signature, when the calls have to follow.
    pub fn change(&self, language: &str, code: &Code, caret: usize) -> Option<(Function, Change)> {
        let Self { text, was, now } = self;
        let is_of_it = text.get(..was.start)? == code.text.get(..now.start)?
            && text.get(was.end..)? == code.text.get(now.end..)?;
        if !is_of_it {
            return None;
        }
        let function = function_at(code, caret).ok()?;
        let head = head_of(code, function.node)?;
        // The person sees the name change with Rename: the server does not know who said the old one.
        let name = code.syntax.range(function.declared.name);
        let is_in = |around: &Range<usize>| around.start <= now.start && now.end <= around.end;
        let is_apart = name.end < now.start || now.end < name.start || name.end == now.start;
        if !is_in(&head) || !is_apart {
            return None;
        }
        let place = match function.is_a_constructor {
            true => code.syntax.range(function.node).start,
            false => name.start,
        };
        let place = match place < now.start {
            true => place,
            false => place - now.end + was.end,
        };
        let before = Code::read(language, text.clone())?;
        let former = function_at(&before, place).ok()?;
        let own = |code: &Code, function: &Function| code.of(function.declared.name).to_owned();
        let is_the_same = own(&before, &former) == own(code, &function)
            && former.is_a_constructor == function.is_a_constructor;
        if !is_the_same {
            return None;
        }
        let (before, after) = (
            signature_of(&before, &former),
            signature_of(code, &function),
        );
        let change = followed(before, after);
        change.is_for_the_calls().then_some((function, change))
    }
}

/// From the beginning of a function, or of its name when that stands before it, to its body.
fn head_of(code: &Code, node: Id) -> Option<Range<usize>> {
    let syntax = &code.syntax;
    let body = syntax.child(node, Role::Body)?;
    let of = syntax
        .parent(node)
        .filter(|_| syntax.role(node) == Role::Value);
    let start = syntax.range(of.unwrap_or(node)).start;
    Some(start..syntax.range(body).start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::text::difference;

    /// What the calls of the function at `‸` in the last text have to follow, after the person made the texts one after
    /// another: for each parameter the number of the one it was.
    fn follows(texts: &[&str]) -> Option<Vec<Option<usize>>> {
        let caret = texts.last()?.find('‸').expect("a caret");
        let texts = texts.iter().map(|text| Arc::from(text.replace('‸', "")));
        let texts: Vec<Arc<str>> = texts.collect();
        let mut watched = Watched::default();
        for pair in texts.windows(2) {
            let (replaced, new) = difference(&pair[0], &pair[1]).expect("another text");
            watched.edited(&pair[1], &texts[0], replaced, new.len());
        }
        let code = Code::read("typescript", texts.last()?.clone()).unwrap();
        let (_, change) = watched.former()?.change("typescript", &code, caret)?;
        let parameters = change.after.parameters.iter();
        Some(parameters.map(|parameter| parameter.from).collect())
    }

    #[test]
    fn n49_nv149_an_edit_of_a_head_is_seen() {
        let new = Some(vec![Some(0), None]);
        assert_eq!(
            follows(&["function f(a: A) {}", "function f(a: A, ‸b: B) {}"]),
            new
        );
        // Key by key, and with something else edited before.
        assert_eq!(
            follows(&[
                "let c;\nfunction f(a) {\n  c;\n}\n",
                "let cd;\nfunction f(a) {\n  c;\n}\n",
                "let cd;\nfunction f(a) {\n  cd;\n}\n",
                "let cd;\nfunction f(a,) {\n  cd;\n}\n",
                "let cd;\nfunction f(a, b) {\n  cd;\n}\n",
                "let cd;\nfunction f(a, ‸bc) {\n  cd;\n}\n",
            ]),
            new
        );
        // At both ends of the head.
        assert_eq!(
            follows(&[
                "const f = (a: { b: B }, c: C) => a;",
                "const f = (d: D, a: { b: B }, c: C) => a;",
                "const f = (d: D, ‸a: { b: B }) => a;",
            ]),
            Some(vec![None, Some(0)])
        );
        assert_eq!(
            follows(&[
                "class A {\n  run(a, b) {}\n}",
                "class A {\n  run(b, ‸a) {}\n}"
            ]),
            Some(vec![Some(1), Some(0)])
        );
        assert_eq!(
            follows(&[
                "class A {\n  constructor(a: A) {}\n}",
                "class A {\n  constructor(‸) {}\n}"
            ]),
            Some(Vec::new())
        );
    }

    #[test]
    fn n49_nv149_what_the_calls_do_not_have_to_follow() {
        for texts in [
            // Another name, another type, one that may be left out.
            &["function f(a: A) {}", "function f(‸b: A) {}"][..],
            &["function f(a: A) {}", "function f(‸a: B) {}"],
            &["function f(a: A) {}", "function f(‸a: A, b?: B) {}"],
            // It is as it was.
            &[
                "function f(a) {}",
                "function f(a, b) {}",
                "function f(‸a) {}",
            ],
            // The code has a mistake yet.
            &["function f(a) {}", "function f(‸a, b: ) {}"],
            // The function has another name: nothing says that one.
            &["function f(a) {}", "function g(‸a, b) {}"],
            // Another function was edited after it, or its body.
            &[
                "function f(a) {}\nfunction g(a) {}",
                "function f(a, b) {}\nfunction g(a) {}",
                "function f(‸a, b) {}\nfunction g(a, b) {}",
            ],
            &[
                "function f(a) { a; }",
                "function f(a, b) { a; }",
                "function f(‸a, b) { b; }",
            ],
        ] {
            assert_eq!(follows(texts), None, "{texts:?}");
        }
    }

    #[test]
    fn n49_what_stands_between_two_edits_of_a_head() {
        for between in [
            ": A, b",
            "a: { b: B; c: C }, ",
            "({ a }: A = {}): ",
            " => void, ",
        ] {
            assert!(may_be_in_a_head(between), "{between}");
        }
        for between in [") {\n  a", " => {", ": void;\n  other(", "): A {}\n"] {
            assert!(!may_be_in_a_head(between), "{between}");
        }
    }
}

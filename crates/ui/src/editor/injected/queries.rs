//! Strings whose text says itself what language it is in (L28, LG-084, docs/decisions/0208): a query of SQL and of GraphQL.
//! A sentence for people begins with the same words now and then, so a word alone is not enough: `SELECT` wants its `FROM`,
//! and a query in small letters some sign no sentence has.

use super::languages::Embedded;

/// How a statement of SQL begins, and one of the words that has to come later; none: the beginning is enough.
const STATEMENTS: [(&str, &[&str]); 10] = [
    ("ALTER TABLE", &[]),
    (
        "CREATE",
        &["TABLE", "INDEX", "VIEW", "FUNCTION", "TRIGGER", "TYPE"],
    ),
    ("DELETE FROM", &[]),
    ("DROP", &["TABLE", "INDEX", "VIEW"]),
    ("INSERT INTO", &["VALUES", "SELECT", "DEFAULT"]),
    ("MERGE INTO", &["USING"]),
    ("SELECT", &["FROM"]),
    ("TRUNCATE TABLE", &[]),
    ("UPDATE", &["SET"]),
    ("WITH", &["SELECT", "INSERT", "UPDATE", "DELETE"]),
];
/// What a query has and a sentence has not.
const SIGNS: [char; 5] = ['*', '=', '?', '$', '%'];
/// So far a query is read: what it is, its beginning says.
const FAR: usize = 4096;

/// Whether a text is a query of a language; of no other language than SQL and GraphQL is that known.
pub fn is_query(language: &Embedded, text: &str) -> bool {
    let text = &text[..text.floor_char_boundary(FAR)];
    match language.name {
        "SQL" => is_sql(text),
        "GraphQL" => is_graphql(text),
        _ => false,
    }
}

fn is_sql(text: &str) -> bool {
    let mut text = text.trim_start();
    while let Some(comment) = text.strip_prefix("--") {
        let end = comment.find('\n').unwrap_or(comment.len());
        text = comment[end..].trim_start();
    }
    let mut words = text
        .split(|sign: char| !(sign.is_alphanumeric() || sign == '_'))
        .filter(|word| !word.is_empty());
    let Some(first) = words.clone().next() else {
        return false;
    };
    let is_small = first.chars().all(char::is_lowercase);
    if !is_small && !first.chars().all(char::is_uppercase) {
        // `Select a file`: a sentence.
        return false;
    }
    let is_word = |word: &str, wanted: &str| match is_small {
        true => word.eq_ignore_ascii_case(wanted),
        false => word == wanted,
    };
    let statement = STATEMENTS.iter().find(|(begins, _)| {
        let mut words = words.clone();
        let mut begins = begins.split(' ');
        begins.all(|wanted| words.next().is_some_and(|word| is_word(word, wanted)))
    });
    let Some((begins, later)) = statement else {
        return false;
    };
    let has_later = later.is_empty() || {
        let count = begins.split(' ').count();
        let mut rest = words.by_ref().skip(count);
        rest.any(|word| later.iter().any(|wanted| is_word(word, wanted)))
    };
    has_later && (!is_small || text.contains(SIGNS) || text.contains('\n'))
}

fn is_graphql(text: &str) -> bool {
    let text = text.trim_start();
    let end = text.find(|sign: char| !sign.is_ascii_alphabetic());
    let (first, rest) = text.split_at(end.unwrap_or(text.len()));
    let rest = rest.trim_start();
    let name = rest.find(|sign: char| !(sign.is_ascii_alphanumeric() || sign == '_'));
    let (name, after) = rest.split_at(name.unwrap_or(rest.len()));
    let after = after.trim_start();
    match first {
        "query" | "mutation" | "subscription" => {
            // One without a name may have variables too: `query ($id: ID!) {`.
            let variables = after.strip_prefix('(').map(str::trim_start);
            after.starts_with('{')
                || variables.is_some_and(|it| it.starts_with('$'))
                || !name.is_empty() && after.starts_with(['(', '@'])
        }
        "fragment" => !name.is_empty() && after.starts_with("on ") && after.contains('{'),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(language: &str, text: &str) -> bool {
        is_query(Embedded::of(language).unwrap(), text)
    }

    /// L28, LG-084: a query of SQL says itself that it is one; a sentence that begins with its words is none.
    #[test]
    fn l28_lg084_a_query_of_sql() {
        for text in [
            "SELECT id FROM users",
            "SELECT\n  *\nFROM ${table}",
            "  -- the users\n  SELECT id FROM users",
            "select * from users",
            "select id from users where id = $1",
            "select id\nfrom users",
            "INSERT INTO users (id) VALUES (1)",
            "UPDATE users SET name = 'a'",
            "DELETE FROM users",
            "delete from users where id = ?",
            "CREATE UNIQUE INDEX a ON b (c)",
            "WITH a AS (SELECT 1) SELECT * FROM a",
            "ALTER TABLE users ADD COLUMN a int",
        ] {
            assert!(is("SQL", text), "{text}");
        }
        for text in [
            "",
            "Select a file from the list",
            "select the one from the list",
            "SELECT",
            "SELECTED FROM",
            "update the settings",
            "UPDATE AVAILABLE",
            "Create a table",
            "with love",
            "drop a file here",
            "a SELECT id FROM users",
        ] {
            assert!(!is("SQL", text), "{text}");
        }
    }

    /// L28, LG-084: so does one of GraphQL.
    #[test]
    fn l28_lg084_a_query_of_graphql() {
        for text in [
            "query { user { id } }",
            "\n  query User($id: ID!) {\n    user(id: $id) { id }\n  }\n",
            "mutation Add { add }",
            "fragment A on User { id }",
            "query User @cached { id }",
            "query ($id: ID!) { user(id: $id) { id } }",
            "mutation(\n  $id: ID!\n) {\n  remove(id: $id)\n}",
        ] {
            assert!(is("GraphQL", text), "{text}");
        }
        for text in [
            "",
            "query",
            "query the server",
            "query (the server)",
            "mutation @ work",
            "mutation of a gene",
            "fragment of a text",
            "queries { a }",
            "{ user { id } }",
            "query=a(b)",
        ] {
            assert!(!is("GraphQL", text), "{text}");
        }
        assert!(!is("HTML", "<b>a</b>"));
    }

    /// NFR-1: a long text is read to a limit.
    #[test]
    fn l28_nfr1_a_long_text_is_read_to_a_limit() {
        assert!(!is("SQL", &format!("SELECT {}FROM a", "ж ".repeat(4096))));
    }
}

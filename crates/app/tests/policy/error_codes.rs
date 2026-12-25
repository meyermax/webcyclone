//! AG-6, AG-7: every error code an agent may meet is on the page `docs/agent/errors.md` with what happened and what
//! to do (docs/decisions/0100). The codes of the core and of the control API are checked where they are listed
//! (`crates/control_api/tests/agent_docs.rs`); here — where every crate is in reach — the codes the core does not list:
//! the ones of the converter of TypeScript, and the ones the sources write as text where they make an error. A new
//! such code without its line in `webcyclone_control_api::codes::OTHER` fails here with its name and place; a line
//! whose code no source makes any more fails too.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use webcyclone_control_api::codes;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

/// The Rust files of the product: `src` of every crate, without the tests.
fn sources() -> Vec<PathBuf> {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "tests" && name != "channel_tests" {
                    walk(&path, files);
                }
            } else if name.ends_with(".rs") && name != "tests.rs" {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    let crates = repository().join("crates");
    let mut roots: Vec<PathBuf> = std::fs::read_dir(&crates)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    roots.extend(
        std::fs::read_dir(crates.join("builtin"))
            .unwrap()
            .flatten()
            .map(|entry| entry.path()),
    );
    for root in roots {
        walk(&root.join("src"), &mut files);
    }
    files.sort();
    files
}

/// Whether a text has the form of a code: `<area>.<reason>`, lowercase Latin letters, digits and dashes.
fn is_code(text: &str) -> bool {
    let Some((area, reason)) = text.split_once('.') else {
        return false;
    };
    let part = |part: &str| {
        part.starts_with(|c: char| c.is_ascii_lowercase())
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    part(area) && part(reason) && !["toml", "json", "ts", "md", "rs", "wasm"].contains(&reason)
}

/// The first string literal of a text.
fn first_literal(text: &str) -> Option<&str> {
    let start = text.find('"')? + 1;
    let end = start + text[start..].find('"')?;
    Some(&text[start..end])
}

/// Where the sources make an error with a code written as text, and the code: the first literal after
/// `ApiError::new(`, after a helper that takes the code among its first arguments (`error(`, `refuse(`,
/// `host_error(`, `told(`, `problem(`) or after `=> (`, within two lines; `code: "…"`; `Self::… => "…"` of a
/// function `as_str` (an enum of codes); a constant `const …: &str = "…"` an `ApiError::new(` of the same file names.
fn written_codes(file: &str) -> Vec<(usize, String)> {
    // The tests of a file are at its end.
    let file = file.split("\n#[cfg(test)]").next().unwrap_or(file);
    let lines: Vec<&str> = file.lines().collect();
    let mut found = Vec::new();
    let markers = [
        "ApiError::new(",
        " error(",
        "(error(",
        "refuse(",
        "host_error(",
        "told(",
        "problem(",
        "=> (",
    ];
    let mut function = "";
    for (index, line) in lines.iter().enumerate() {
        let code_line = line.trim_start();
        if code_line.starts_with("//") {
            continue;
        }
        if let Some(at) = code_line.find("fn ") {
            let name = &code_line[at + 3..];
            function = &name[..name.find(['(', '<']).unwrap_or(name.len())];
        }
        if let Some(at) = line.find("code: \"")
            && let Some(code) = first_literal(&line[at..])
            && is_code(code)
        {
            found.push((index + 1, code.to_owned()));
        }
        if function == "as_str"
            && code_line.starts_with("Self::")
            && let Some((_, value)) = code_line.split_once(" => ")
            && let Some(code) = first_literal(value)
            && value.trim_start().starts_with('"')
            && is_code(code)
        {
            found.push((index + 1, code.to_owned()));
        }
        for marker in markers {
            let Some(at) = line.find(marker) else {
                continue;
            };
            // A helper by its own name, not `with_problem(`; a tuple only where a function makes an error.
            let word = marker.trim_start_matches([' ', '(']);
            let before = line[..at + marker.len() - word.len()].chars().last();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                || (marker == "=> ("
                    && !(line.trim_end().ends_with("=> (") && function.contains("error")))
            {
                continue;
            }
            let mut call = line[at + marker.len()..].to_owned();
            for next in lines.iter().skip(index + 1).take(2) {
                call.push(' ');
                call.push_str(next);
            }
            // The first literal of the call, before it ends.
            let call = call.split(");").next().unwrap_or(&call);
            if let Some(code) = first_literal(call)
                && is_code(code)
            {
                found.push((index + 1, code.to_owned()));
            }
        }
    }
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim_start();
        if let Some(rest) = line
            .strip_prefix("const ")
            .or_else(|| line.strip_prefix("pub const "))
            && let Some((name, value)) = rest.split_once(": &str = ")
            && let Some(code) = first_literal(value)
            && is_code(code)
            && file.contains(&format!("ApiError::new({name}"))
        {
            found.push((index + 1, code.to_owned()));
        }
    }
    found
}

/// Texts the search takes for codes and that are not: the keys of the messages of the notifications of a push of the
/// built-in git, which it makes with a helper of the same name as the one of the application that makes errors.
const NOT_CODES: [&str; 5] = [
    "git.force-pushed",
    "git.push-up-to-date",
    "git.pushed",
    "git.pushed-created",
    "git.pushed-new",
];

/// Every code the sources write as text, with the places it is made.
fn codes_in_the_sources() -> BTreeMap<String, Vec<String>> {
    let root = repository();
    let mut codes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        let shown = path.strip_prefix(&root).unwrap().display().to_string();
        for (line, code) in written_codes(&text) {
            if NOT_CODES.contains(&code.as_str()) {
                continue;
            }
            codes
                .entry(code)
                .or_default()
                .push(format!("{shown}:{line}"));
        }
    }
    codes
}

/// AG-6, AG-7: the codes of the converter of TypeScript and every code the sources write as text are on the page of
/// the error codes, and every code of the table of the others is still made somewhere.
#[test]
fn ag6_ag7_every_code_an_agent_may_meet_is_explained() {
    let explained: BTreeSet<&str> = codes::every().iter().map(|code| code.code).collect();
    let mut problems = Vec::new();
    for code in webcyclone_plugin_typescript::Code::ALL {
        if !explained.contains(code.as_str()) {
            problems.push(format!(
                "{}: a code of the converter of TypeScript without its explanation: add it to OTHER in \
                 crates/control_api/src/codes.rs",
                code.as_str()
            ));
        }
    }
    let written = codes_in_the_sources();
    for (code, places) in &written {
        if !explained.contains(code.as_str()) {
            problems.push(format!(
                "{code} ({}): a code an agent may meet without its explanation: add it to OTHER in \
                 crates/control_api/src/codes.rs, then run `sh scripts/update-plugin-api.sh`",
                places.join(", ")
            ));
        }
    }
    let converter: BTreeSet<&str> = webcyclone_plugin_typescript::Code::ALL
        .iter()
        .map(|code| code.as_str())
        .collect();
    for other in codes::OTHER {
        if !written.contains_key(other.code) && !converter.contains(other.code) {
            problems.push(format!(
                "{}: in OTHER of crates/control_api/src/codes.rs, but no source makes it: remove it",
                other.code
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// AG-6: the search of the sources finds the codes made in each way they are made; it is not blind.
#[test]
fn ag6_the_search_of_the_sources_finds_the_codes() {
    let written = codes_in_the_sources();
    for code in [
        "plugin.trap",
        "plugin.stack-overflow",
        "plugin.out-of-memory",
        "plugin.reads-no-files",
        "plugin.too-slow",
        "plugin.engine",
        "grammar.too-deep",
        "app.session-late",
        "app.settings-late",
        "git.blame-failed",
        "git.unreadable",
        "editor.no-window",
        "lsp.server-error",
    ] {
        assert!(written.contains_key(code), "{code} is not found");
    }
    let sample = "fn a() {\n    ApiError::new(\n        \"acme.one\",\n    );\n    host_error(id, \"acme.two\", m);\n    \
                  let e = ApiError { code: \"acme.three\".into() };\n    let f = x.error(\"plugin.toml\");\n}\n\
                  const SLOW: &str = \"acme.four\";\nfn b() { ApiError::new(SLOW, x) }\n#[cfg(test)]\nmod tests {\n    \
                  fn c() { ApiError::new(\"acme.five\") }\n}\n";
    let found: Vec<String> = written_codes(sample)
        .into_iter()
        .map(|(_, code)| code)
        .collect();
    assert_eq!(found, ["acme.one", "acme.two", "acme.three", "acme.four"]);
}

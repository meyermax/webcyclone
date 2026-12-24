//! AG-6, AG-7: the documentation for agents (`docs/agent`, docs/decisions/0100) — the pages made from data are what
//! the data gives, every file of the folder is in the binary as it is on the disk, every link of a page leads to a
//! file of the documentation, every page says what it is, and `docs.get` gives each one within the limit of its
//! answer. `sh scripts/update-plugin-api.sh` writes the made pages.

use std::{
    collections::BTreeSet,
    ffi::OsStr,
    path::{Path, PathBuf},
};

use webcyclone_control_api::{
    codes,
    documentation::{self, FOLDER, OVERVIEW},
    pages::{
        CLOSED_PAGE, ERRORS_PAGE, PORT_PAGE, closed_page, errors_page, port_parts, port_parts_with,
        with_parts,
    },
    policy::{CLOSED, CLOSED_SETTINGS},
    table,
};
use webcyclone_core::ErrorCode;

/// Set to `1` by `scripts/update-plugin-api.sh`: write the files instead of checking them. So does the variable that
/// writes the golden texts, whose difference is read before it is committed as well.
const UPDATE: [&str; 2] = ["WEBCYCLONE_UPDATE_PLUGIN_API", "WEBCYCLONE_BLESS"];

fn is_update() -> bool {
    UPDATE
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| value == OsStr::new("1")))
}

fn repository() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    dir.ancestors()
        .nth(2)
        .expect("crates/control_api is two levels down")
        .to_owned()
}

fn check_or_update(path: &str, expected: &str) {
    let path = repository().join(path);
    if is_update() {
        std::fs::write(&path, expected).expect("the generated file is writable");
        return;
    }
    let actual = std::fs::read_to_string(&path).unwrap_or_default();
    let difference = expected
        .lines()
        .zip(actual.lines().chain(std::iter::repeat("")))
        .enumerate()
        .find(|(_, (expected, actual))| expected != actual);
    if let Some((line, (expected, actual))) = difference {
        panic!(
            "{} is not what the data gives, run `sh scripts/update-plugin-api.sh`\nline {}:\n  expected: {expected}\n  \
             found:    {actual}",
            path.display(),
            line + 1
        );
    }
    assert_eq!(
        expected,
        actual,
        "{}: only the ends of the files differ",
        path.display()
    );
}

/// AG-6, AG-7: every code of the core is explained once, no code is in two tables, every text is one line for an
/// agent; and the page of the codes is what the tables give.
#[test]
fn ag6_ag7_every_code_is_explained_and_the_page_of_errors_matches_the_data() {
    let problems = codes::problems();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let page = errors_page();
    for code in ErrorCode::ALL {
        assert!(
            page.contains(&format!("- `{}`: ", code.as_str())),
            "{} is not on the page",
            code.as_str()
        );
    }
    for other in codes::OTHER {
        assert!(
            page.contains(&format!("- `{}`: ", other.code)),
            "{} is not on the page",
            other.code
        );
    }
    check_or_update(ERRORS_PAGE, &page);
}

/// AG-7, AG-12: the parts of the page of the port that come from the task are what the task has — its rules word for
/// word, the steps after the sources are written as far as their methods answer, every code of a port — so the page
/// and the task never say two things (docs/decisions/0132).
#[test]
fn ag7_ag12_the_page_of_the_port_matches_the_task() {
    let page = std::fs::read_to_string(repository().join(PORT_PAGE)).unwrap();
    let made =
        with_parts(&page, &port_parts()).unwrap_or_else(|problem| panic!("{PORT_PAGE}: {problem}"));
    for rule in webcyclone_control_api::port_task::RULES {
        assert!(made.contains(&format!("- {rule}\n")), "{rule}");
    }
    for code in ErrorCode::ALL.iter().map(|code| code.as_str()) {
        if code.starts_with("port.") || code == "plugin.module-refused" {
            assert!(made.contains(&format!("- `{code}`\n")), "{code}");
        }
    }
    check_or_update(PORT_PAGE, &made);
}

/// AG-7, AG-12: the steps of the page after the sources are written say only what answers — as the task does — and,
/// while the method that turns a port on waits and the check answers, that a port ends at the check.
#[test]
fn ag7_ag12_the_page_of_the_port_names_only_the_steps_that_answer() {
    use webcyclone_control_api::port_task::{AFTER, NOT_TURNED_ON};
    let after = |answers: &dyn Fn(&str) -> bool| {
        let parts = port_parts_with(answers);
        let (_, steps) = parts
            .into_iter()
            .find(|(name, _)| *name == "after")
            .unwrap();
        steps
    };
    let (check, turn_on) = (AFTER[0], AFTER[AFTER.len() - 1]);
    let all = after(&|_| true);
    assert_eq!(all, format!("5. {}\n6. {}\n", check.1, turn_on.1));
    let partly = after(&|method| method == check.0);
    assert_eq!(partly, format!("5. {}\n\n{NOT_TURNED_ON}\n", check.1));
    let none = after(&|_| false);
    assert!(
        none.starts_with("5. This WebCyclone cannot compile a port or turn it on yet"),
        "{none}"
    );
    assert!(
        !none.contains(check.0) && !none.contains(turn_on.0),
        "{none}"
    );
}

/// AG-7: a part made from data is found by its markers, and a page without one, or with one nothing makes, is refused.
#[test]
fn ag7_the_parts_of_a_page_are_replaced_between_their_markers() {
    let parts = vec![("a", "new\n".to_owned())];
    assert_eq!(
        with_parts("x\n<!-- made: a -->\nold\n<!-- end -->\ny\n", &parts).unwrap(),
        "x\n<!-- made: a -->\nnew\n<!-- end -->\ny\n"
    );
    assert!(with_parts("x\n", &parts).is_err(), "a part not on the page");
    assert!(
        with_parts("<!-- made: b -->\n<!-- end -->\n", &parts).is_err(),
        "a part nothing makes"
    );
    assert!(
        with_parts("<!-- made: a -->\nold\n", &parts).is_err(),
        "no end"
    );
}

/// AG-6: the check of the texts finds what an agent could not use.
#[test]
fn ag6_a_text_about_the_sources_is_found() {
    for text in [
        "",
        "two\nlines",
        "see docs/decisions/0078",
        "in crates/core",
        "the field of plugins.wit",
        "a trap of wasmtime",
        "as PL-14 says",
        "like IntelliJ",
    ] {
        assert!(codes::text_problem(text).is_some(), "{text:?}");
    }
    for text in [
        "ask the person to trust the project",
        "add `files.read` to plugin.toml",
        "a call of AG",
        // An agent ports a plugin to Rust (stage 6): the word is the agent's, not of the sources.
        "port the plugin to Rust again",
        "correct the sources in `rust/src/`",
    ] {
        assert_eq!(codes::text_problem(text), None, "{text:?}");
    }
}

/// AG-5, AG-7: the page of what is closed names every closed command with its code, why and what instead, and every
/// closed setting; it is what the rules give.
#[test]
fn ag5_ag7_the_page_of_what_is_closed_matches_the_rules() {
    let page = closed_page();
    for row in CLOSED {
        let line = format!("| `{}` | {} | {} |", row.command, row.why, row.instead);
        assert!(page.contains(&line), "{} is not on the page", row.command);
    }
    for setting in CLOSED_SETTINGS {
        assert!(
            page.contains(&format!("| `{}` |", setting.key)),
            "{}",
            setting.key
        );
    }
    for code in [
        "control.person-only",
        "control.clipboard",
        "dialogs.not-asked",
        "commands.confirmation-only",
    ] {
        assert!(page.contains(code), "{code}");
    }
    check_or_update(CLOSED_PAGE, &page);
}

/// Every file of the folder, as the disk has it now: path from the folder and text.
fn files_on_disk() -> Vec<(String, String)> {
    fn walk(dir: &Path, prefix: &str, files: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let relative = format!("{prefix}{name}");
            if path.is_dir() {
                walk(&path, &format!("{relative}/"), files);
            } else {
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("{relative}: {error}"));
                files.push((relative, text));
            }
        }
    }
    let mut files = Vec::new();
    walk(&repository().join(FOLDER), "", &mut files);
    files.sort();
    files
}

/// AG-7: the binary has every file of `docs/agent` — the pages of every station and the files of their plugins —
/// and each as the disk has it. Skipped while the made pages are being written: the binary has the old ones then.
#[test]
fn ag7_every_file_of_the_folder_is_in_the_binary_as_it_is() {
    if is_update() {
        return;
    }
    let disk = files_on_disk();
    let binary: Vec<(String, String)> = documentation::files()
        .map(|(path, text)| (path.to_owned(), text.to_owned()))
        .collect();
    let on_disk: Vec<&str> = disk.iter().map(|(path, _)| path.as_str()).collect();
    let in_binary: Vec<&str> = binary.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        in_binary, on_disk,
        "the files of {FOLDER}: build again, the build script walks the folder"
    );
    for ((path, text), (_, disk)) in binary.iter().zip(&disk) {
        // A page without the comments for the people who keep it, another file as it is.
        let shown = match documentation::is_page(path) {
            true => documentation::for_agent(disk),
            false => disk.clone(),
        };
        assert!(
            *text == shown,
            "{path}: the binary has another text than the disk"
        );
    }
    assert!(
        documentation::file(OVERVIEW).is_some(),
        "the overview {OVERVIEW}"
    );
}

/// The pages of the extension points and their examples are made by another part of the work on the documentation
/// (`points/`, `examples/`): a link into them counts once the binary has any of them, so that this test passes before
/// and after the two parts come together (docs/decisions/0100).
fn of_a_part_not_here(link: &str) -> bool {
    ["points/", "examples/"].iter().any(|folder| {
        link.starts_with(folder)
            && !documentation::files().any(|(path, _)| path.starts_with(folder))
    })
}

/// AG-7: every relative link of every page leads to a file of the documentation: a page given alone by `docs.get`
/// can be followed.
#[test]
fn ag7_every_link_of_a_page_leads_to_a_file_of_the_documentation() {
    let mut problems = Vec::new();
    for (path, text) in documentation::files() {
        if !documentation::is_page(path) {
            continue;
        }
        for link in documentation::links(path, text) {
            let there =
                documentation::file(&link).is_some() || !documentation::folder(&link).is_empty();
            if !there && !of_a_part_not_here(&link) {
                problems.push(format!(
                    "{path}: the link to `{link}` leads to no file of {FOLDER}"
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// AG-7: the test of the links finds a link that leads nowhere and one that leads out of the documentation.
#[test]
fn ag7_a_broken_link_is_found() {
    let links = documentation::links(
        "recipes/a.md",
        "[x](../nope.md) [y](../../outside.md) [z](../README.md) [w](first-command/)",
    );
    let broken: Vec<&String> = links
        .iter()
        .filter(|link| {
            documentation::file(link).is_none() && documentation::folder(link).is_empty()
        })
        .collect();
    assert_eq!(broken, ["nope.md", "../outside.md"]);
}

/// AG-7: `docs.list` names every page once, the overview first, each with its title and a line about it; the names
/// of the files are lowercase Latin letters, digits and dashes.
#[test]
fn ag7_every_page_is_listed_with_a_title_and_what_it_is_about() {
    let pages = documentation::pages();
    assert_eq!(pages.first().map(|page| page.path.as_str()), Some(OVERVIEW));
    let listed: BTreeSet<&str> = pages.iter().map(|page| page.path.as_str()).collect();
    assert_eq!(listed.len(), pages.len(), "a page listed twice");
    let all: BTreeSet<&str> = documentation::files()
        .map(|(path, _)| path)
        .filter(|path| documentation::is_page(path))
        .collect();
    assert_eq!(listed, all);
    for page in &pages {
        let text = documentation::file(&page.path).unwrap();
        assert!(
            documentation::title(text).is_some(),
            "{}: no heading `# …`",
            page.path
        );
        assert!(
            !page.about.is_empty() && !page.about.contains('\n'),
            "{}: no line about it",
            page.path
        );
        let name = page
            .path
            .rsplit('/')
            .next()
            .unwrap()
            .trim_end_matches(".md");
        let fits = name == "README"
            || name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        assert!(
            fits,
            "{}: a name of a page is lowercase Latin letters, digits and dashes",
            page.path
        );
    }
}

/// AG-7, REL-1: `docs.get` gives every file of the documentation within the limit of its answer, and the overview
/// without a path; an unknown path is `docs.not-found` with the nearest paths.
#[test]
fn ag7_rel1_docs_get_gives_every_file_within_its_limit() {
    let method = table::find("docs.get").unwrap();
    for (path, text) in documentation::files() {
        let answer = documentation::get(Some(path)).unwrap();
        assert_eq!(answer.text, text);
        let length = serde_json::to_string(&answer).unwrap().len();
        assert!(
            length <= method.limits.output,
            "{path}: {length} bytes, more than the answer of docs.get takes"
        );
    }
    assert_eq!(documentation::get(None).unwrap().path, OVERVIEW);
    let missing = documentation::get(Some("eror.md")).unwrap_err();
    assert_eq!(missing.code, "docs.not-found");
    assert!(missing.fix.contains("`errors.md`"), "{missing}");
    let elsewhere = documentation::get(Some("docs/agent/README.md")).unwrap_err();
    assert!(elsewhere.fix.contains("`README.md`"), "{elsewhere}");
    let recipes = documentation::get(Some("recipes/first-command/")).unwrap_err();
    assert_eq!(recipes.code, "docs.not-found");
    assert!(
        recipes.fix.contains("`recipes/first-command/src/main.ts`"),
        "{recipes}"
    );
    let outside = documentation::get(Some("../README.md")).unwrap_err();
    assert_eq!(outside.code, "control.invalid-params");
    assert!(outside.fix.contains("`README.md`"), "{outside}");
}

/// What a reader of the documentation for agents cannot follow: an id of a requirement of the specification, "the
/// guide", a path of the repository of WebCyclone or a record of its decisions.
fn names_the_unseen(line: &str) -> bool {
    let requirement = line
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|word| {
            let Some((letters, number)) = word.split_once('-') else {
                return false;
            };
            (2..=4).contains(&letters.len())
                && letters.chars().all(|c| c.is_ascii_uppercase())
                && letters != "UTF"
                && !number.is_empty()
                && number.chars().all(|c| c.is_ascii_digit())
        });
    requirement
        || line.contains("the guide")
        || line.contains("GUIDE.md")
        || line.contains("crates/")
        || line.contains("plugin-sdk/")
        || line.contains("docs/decisions")
        || line.contains("scripts/")
}

/// AG-7 (review B of stage 5, finding C1, its class): every file `plugins.create` writes into the folder of a new
/// plugin — the first files an agent reads after the documentation, `webcyclone.d.ts` among them — names nothing the
/// agent cannot see; nor does any page of the documentation, with or without parentheses around an id.
#[test]
fn ag7_the_files_of_a_new_plugin_and_the_pages_name_nothing_the_reader_cannot_see() {
    let mut found = Vec::new();
    let template = repository().join("plugin-sdk/template");
    let mut files = Vec::new();
    let mut folders = vec![template.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => folders.push(path),
                false => files.push(path),
            }
        }
    }
    assert!(files.len() >= 5, "the template: {files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let shown = file.strip_prefix(&template).unwrap().display().to_string();
        for (number, line) in text.lines().enumerate() {
            if names_the_unseen(line) {
                found.push(format!("template {shown}:{}: {}", number + 1, line.trim()));
            }
        }
    }
    for (path, text) in documentation::files() {
        for (number, line) in text.lines().enumerate() {
            if names_the_unseen(line) {
                found.push(format!("docs/agent/{path}:{}: {}", number + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} lines, the first ones:\n{}",
        found.len(),
        found
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    for (line, unseen) in [
        ("A third-party plugin (PL-14) reads", true),
        ("PL-14: a plugin", true),
        ("see crates/plugin_api/GUIDE.md", true),
        ("UTF-16 code units", false),
        ("the key `ctrl-alt-d`", false),
    ] {
        assert_eq!(names_the_unseen(line), unseen, "{line}");
    }
}

/// AG-7 (review B of stage 6, finding 18): no page an agent reads — by `docs.get`, the resources of MCP, the folder of a
/// session of Claude Code — has a comment for the people who keep it outside of its blocks of code, nor tells it not to
/// edit the page; the pages of the repository keep the parts made from data and the steps of a person of the recipes.
#[test]
fn ag7_no_page_an_agent_reads_has_a_comment_for_the_people_who_keep_it() {
    for (path, text) in documentation::files() {
        if !documentation::is_page(path) {
            continue;
        }
        let mut in_code = false;
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            assert!(in_code || !line.contains("<!--"), "{path}: {line}");
            assert!(!line.contains("do not edit"), "{path}: {line}");
        }
    }
    let port = std::fs::read_to_string(repository().join(FOLDER).join("port.md")).unwrap();
    assert!(
        port.contains("<!-- made: rules -->"),
        "the page keeps its parts"
    );
    // A comment in a line, over lines, and in a block of code; of the empty lines left, one.
    assert_eq!(
        documentation::for_agent("a <!-- x --> b\n<!-- y\nz -->\n\n\nc\n```\n<!-- kept -->\n```\n"),
        "a  b\n\nc\n```\n<!-- kept -->\n```\n"
    );
}

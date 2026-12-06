//! AG-1, AG-7: the reference of the methods (`docs/agent/methods.md`) and the shapes of the methods of this version
//! (`methods.stamp`) are what the table gives. `sh scripts/update-plugin-api.sh` writes both, like every output of
//! the generator of the contract (AR-2); it refuses to write a stamp whose shapes changed while the version did not.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use webcyclone_control_api::{
    API_VERSION,
    reference::{PAGE, STAMP, methods_page, page, stamp, version_moved},
    table,
};

/// Set to `1` by `scripts/update-plugin-api.sh`: write the files instead of checking them.
const UPDATE: &str = "WEBCYCLONE_UPDATE_PLUGIN_API";

fn is_update(variable: Option<&OsStr>) -> bool {
    variable.is_some_and(|value| value == "1")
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
    if is_update(std::env::var_os(UPDATE).as_deref()) {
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
            "{} is not what the table of methods gives, run `sh scripts/update-plugin-api.sh`\nline {}:\n  expected: \
             {expected}\n  found:    {actual}",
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

#[test]
fn ag1_ag7_the_reference_of_the_methods_and_the_stamp_match_the_table() {
    let now = stamp(API_VERSION, table::all());
    // The first stamp has nothing to follow; without one the check below fails.
    if let Ok(recorded) = std::fs::read_to_string(repository().join(STAMP))
        && let Err(problem) = version_moved(&recorded, &now)
    {
        panic!("{STAMP}: {problem}");
    }
    check_or_update(STAMP, &now);
    check_or_update(PAGE, &methods_page());
}

#[test]
fn ag1_the_check_becomes_an_update_only_on_purpose() {
    assert!(is_update(Some(OsStr::new("1"))));
    for value in ["", "0", "no", "true", "11", " 1"] {
        assert!(!is_update(Some(OsStr::new(value))), "`{value}`");
    }
    assert!(!is_update(None));
}

/// The rule of the version, on stamps made from the table and changed by hand.
#[test]
fn ag1_a_changed_shape_needs_a_greater_version() {
    let now = stamp("0.1.0", table::all());
    assert_eq!(version_moved(&now, &now), Ok(()));
    let first = now
        .lines()
        .find(|line| line.ends_with("  app.info"))
        .expect("app.info is stamped");
    let changed = now.replace(first, "0000000000000000  app.info");
    let problem = version_moved(&changed, &now).unwrap_err();
    assert!(
        problem.contains("app.info changed") && problem.contains("API_VERSION is still 0.1.0"),
        "{problem}"
    );
    assert_eq!(
        version_moved(&changed, &now.replace("api 0.1.0", "api 0.2.0")),
        Ok(())
    );
    let gone = now.replace(&format!("{first}\n"), "");
    let problem = version_moved(&now, &gone).unwrap_err();
    assert!(problem.contains("app.info is gone"), "{problem}");
    let problem = version_moved(&gone, &now).unwrap_err();
    assert!(problem.contains("app.info is new"), "{problem}");
    let problem = version_moved(&now.replace("api 0.1.0", "api 1.0.0"), &now).unwrap_err();
    assert!(problem.contains("went back"), "{problem}");
}

/// A text is no change of the API: the words of the schemas are not in the shape.
#[test]
fn ag1_a_new_word_in_a_description_is_no_new_shape() {
    let method = table::find("plugins.log").expect("a method");
    let shape = webcyclone_control_api::reference::shape(method).to_string();
    assert!(!shape.contains("The last lines"), "{shape}");
    assert!(shape.contains("\"maximum\":1000"), "{shape}");
}

/// The page of a method has everything an agent needs: what it does, its kind, scope, limits, example, both
/// schemas and its errors; the page of this build names only the methods that answer.
#[test]
fn ag7_the_page_of_a_method_has_its_text_schemas_example_and_errors() {
    let full = page(table::all());
    for method in table::all() {
        let start = full
            .find(&format!("\n### `{}`\n", method.name))
            .unwrap_or_else(|| panic!("{} has a section", method.name));
        let section = &full[start..];
        let section = &section[..section[1..]
            .find("\n### ")
            .map_or(section.len(), |end| end + 1)];
        for part in [
            method.summary,
            method.text,
            "- Kind: ",
            "- Limits: request ",
            "Example: `webcyclone ctl ",
            "Parameters:",
            "Answer:",
            "\"$schema\": \"https://json-schema.org/draft/2020-12/schema\"",
        ] {
            assert!(section.contains(part), "{}: no `{part}`", method.name);
        }
        for code in method.errors {
            assert!(
                section.contains(code.as_str()),
                "{}: {}",
                method.name,
                code.as_str()
            );
        }
    }
    let built = methods_page();
    for method in table::all() {
        let named = built.contains(&format!("### `{}`", method.name));
        assert_eq!(
            named,
            !webcyclone_control_api::is_waiting(method.name),
            "{}: the page names a method exactly when it answers",
            method.name
        );
    }
}

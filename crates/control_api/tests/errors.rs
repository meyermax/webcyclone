//! AG-6, AG-7: an error of the control API rides in JSON-RPC whole, and every code of the API is explained for the
//! reference of errors.

use std::collections::BTreeSet;

use serde_json::json;
use webcyclone_control_api::{
    errors::{ABOUT, class, class_of, from_rpc, to_rpc, to_rpc_of, unknown_method},
    table,
};
use webcyclone_core::{
    ErrorCode,
    api::{
        errors::{ApiError, SourcePlace},
        text::Position,
    },
};

#[test]
fn ag6_an_error_rides_in_json_rpc_with_its_class_its_line_and_the_whole_error() {
    let error = ErrorCode::PluginNotFound.error(
        "method plugins.log, params.plugin",
        "there is no plugin acme.nope",
        "the id of a plugin of the project",
        "list the plugins with plugins.list",
    );
    let rpc = to_rpc(&error);
    assert_eq!(rpc["code"], class::METHOD_FAILED);
    assert_eq!(
        rpc["message"],
        "plugin.not-found: there is no plugin acme.nope"
    );
    assert_eq!(
        rpc["data"],
        json!({
            "code": "plugin.not-found",
            "place": "method plugins.log, params.plugin",
            "message": "there is no plugin acme.nope",
            "expected": "the id of a plugin of the project",
            "fix": "list the plugins with plugins.list",
        })
    );
    assert_eq!(from_rpc(&rpc), Some((class::METHOD_FAILED, error)));

    // An error of a plugin keeps its place in the files of the plugin.
    let mut thrown =
        ErrorCode::PluginException.error("plugin acme.hello", "boom", "no exception", "catch it");
    thrown.source = Some(SourcePlace {
        path: "src/main.ts".to_owned(),
        position: Position {
            line: 11,
            character: 4,
        },
    });
    let rpc = to_rpc(&thrown);
    assert_eq!(
        rpc["data"]["source"],
        json!({"path": "src/main.ts", "position": {"line": 11, "character": 4}})
    );
    assert_eq!(from_rpc(&rpc).map(|(_, error)| error), Some(thrown));

    // An error of something that is not WebCyclone: its line is all there is.
    let (code, foreign) = from_rpc(&json!({"code": -32603, "message": "boom"})).expect("an error");
    assert_eq!(code, -32603);
    assert_eq!(foreign.code, "control.unknown-error");
    assert_eq!(foreign.message, "boom");
}

#[test]
fn ag6_the_class_says_who_is_to_blame() {
    for (code, expected) in [
        ("control.invalid-message", class::INVALID_REQUEST),
        ("control.batch", class::INVALID_REQUEST),
        ("control.too-large", class::INVALID_REQUEST),
        ("control.unknown-method", class::METHOD_NOT_FOUND),
        ("control.invalid-params", class::INVALID_PARAMS),
        ("project.not-open", class::METHOD_FAILED),
        ("control.cancelled", class::CANCELLED),
        ("control.safe-mode", class::METHOD_FAILED),
        ("plugin.not-found", class::METHOD_FAILED),
        ("acme.hello.failed", class::METHOD_FAILED),
    ] {
        assert_eq!(class_of(code), expected, "{code}");
    }
    let not_json = to_rpc_of(
        class::PARSE_ERROR,
        &ErrorCode::ControlInvalidMessage.error(
            "the message",
            "not JSON",
            "a JSON object",
            "send JSON",
        ),
    );
    assert_eq!(not_json["code"], class::PARSE_ERROR);
    let error = unknown_method("plugins.lst");
    assert_eq!(error.code, "control.unknown-method");
    assert_eq!(error.place, "method plugins.lst");
    // The methods that do not answer yet are not offered: whole names (`plugins.port` begins `plugins.port-check`).
    let offered: Vec<&str> = error
        .expected
        .trim_start_matches("one of: ")
        .split(", ")
        .collect();
    for method in table::all().filter(|method| webcyclone_control_api::is_waiting(method.name)) {
        assert!(!offered.contains(&method.name), "{}", error.expected);
    }
}

/// The codes the control API brings: its own areas, and the ones it adds to the areas of the core.
fn of_the_control_api(code: ErrorCode) -> bool {
    let text = code.as_str();
    let area = text.split('.').next().unwrap_or_default();
    matches!(
        area,
        "control" | "changes" | "recording" | "contract" | "window"
    ) || matches!(
        text,
        "app.quitting"
            | "project.closed"
            | "project.not-open"
            | "project.ambiguous"
            | "project.opening"
            | "project.untrusted"
            | "docs.not-found"
            | "documents.not-open"
            | "plugin.exists"
            | "tool-windows.hidden"
    )
}

#[test]
fn ag6_ag7_every_code_of_the_control_api_is_in_the_reference_of_errors() {
    let mut explained = BTreeSet::new();
    for about in ABOUT {
        let code = about.code.as_str();
        assert!(explained.insert(code), "{code} is explained twice");
        assert!(
            of_the_control_api(about.code),
            "{code} is not a code of the control API"
        );
        for (part, text) in [
            ("place", about.place),
            ("meaning", about.meaning),
            ("expected", about.expected),
            ("fix", about.fix),
        ] {
            assert!(!text.is_empty(), "{code}: no {part}");
        }
    }
    let missing: Vec<&str> = ErrorCode::ALL
        .into_iter()
        .filter(|code| of_the_control_api(*code))
        .map(ErrorCode::as_str)
        .filter(|code| !explained.contains(code))
        .collect();
    assert!(missing.is_empty(), "not in errors::ABOUT: {missing:?}");
    // Every code of the control API a method names is explained.
    for method in table::all() {
        for code in method
            .errors
            .iter()
            .filter(|code| of_the_control_api(**code))
        {
            assert!(
                explained.contains(code.as_str()),
                "{}: {}",
                method.name,
                code.as_str()
            );
        }
    }
}

/// The codes are the ones of the core: one list of every code, none given twice (`core::ErrorCode`).
#[test]
fn ag6_the_codes_of_the_control_api_are_in_the_one_list_of_the_core() {
    let all: BTreeSet<&str> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(all.len(), ErrorCode::ALL.len());
    for about in ABOUT {
        assert!(all.contains(about.code.as_str()));
    }
    let error: ApiError = ErrorCode::ChangesNoGit.error("p", "m", "e", "f");
    assert_eq!(error.code, "changes.no-git");
}

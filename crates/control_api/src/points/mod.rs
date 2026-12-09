//! The extension points for an agent (AG-2, AG-7, AG-8): the answers of `contract.list` and `contract.get` and the
//! pages of `docs/agent/points`, both from one value ([`get`]). The data comes from the WIT files through the
//! generator (`webcyclone_plugin_api::points`, AR-2); what a function needs from `core::PERMISSION_RULES`; the codes
//! of the errors are the ones of `core::ErrorCode` that the texts name; the example of each point is the folder
//! `docs/agent/examples/<point>`, which the binary carries ([`examples`], written by `sh scripts/update-plugin-api.sh`
//! like every output of the generator, and checked by the test `tests/points.rs`).

use webcyclone_core::{
    ErrorCode, Need,
    api::{
        VERSION,
        errors::ApiError,
        points::{self as data, BUILT_IN_ONLY, Kind, POINTS},
    },
    need_of,
};

use crate::contract::{
    ContractListAnswer, ExampleFile, ManifestTable, PluginExample, Point, PointFunction, PointKind,
    PointSummary, TypeDeclaration,
};

pub mod examples;
mod page;

/// What the binary carries of an example: the point, the id of the plugin, its files by their paths with their texts.
pub type Carried = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

pub use page::{CHECKED_BY, EXAMPLES, INDEX, PAGES, checked_by, index, page};

/// The answer of `contract.list`.
pub fn list() -> ContractListAnswer {
    let points = POINTS.iter().map(|point| PointSummary {
        name: point.name.to_owned(),
        kind: kind(point.kind),
        summary: point.summary.to_owned(),
    });
    ContractListAnswer {
        version: VERSION.to_owned(),
        points: points.collect(),
    }
}

/// The names of the points, in the order of `contract.list`.
pub fn names() -> impl Iterator<Item = &'static str> {
    POINTS.iter().map(|point| point.name)
}

/// The answer of `contract.get`: the point with its example as the binary carries it.
pub fn get(name: &str) -> Result<Point, ApiError> {
    let Some(point) = POINTS.iter().find(|point| point.name == name) else {
        return Err(unknown(name));
    };
    let files = examples::EXAMPLES
        .iter()
        .find(|(point, _, _)| *point == name)
        .map(|(_, id, files)| (*id, *files))
        .unwrap_or(("", &[]));
    let example = PluginExample {
        id: files.0.to_owned(),
        files: files
            .1
            .iter()
            .map(|(path, text)| ExampleFile {
                path: (*path).to_owned(),
                text: (*text).to_owned(),
            })
            .collect(),
    };
    Ok(point_of(point, example))
}

/// The point as an agent reads it, with this example.
fn point_of(point: &data::Point, example: PluginExample) -> Point {
    let manifest = point.table.map(|table| ManifestTable {
        table: table.name.to_owned(),
        schema: serde_json::from_str(table.schema).unwrap_or_default(),
    });
    let mut errors = codes_in(point.text);
    if let Some(table) = point.table {
        errors.extend(codes_in(table.schema));
    }
    errors.sort();
    errors.dedup();
    let functions = point.functions.iter().map(|function| {
        let need = match point.kind {
            Kind::Service => need_of(function.qualified),
            Kind::Handler | Kind::Contribution => None,
        };
        let asked = need.map(asked).unwrap_or_default();
        let mut errors = codes_in(function.text);
        errors.extend(asked.error.map(|code| code.as_str().to_owned()));
        errors.sort();
        errors.dedup();
        PointFunction {
            name: function.script.to_owned(),
            text: function.text.to_owned(),
            declaration: function.declaration.to_owned(),
            permission: asked.permission.map(str::to_owned),
            rule: asked.rule.map(str::to_owned),
            errors,
            throws: function.throws,
        }
    });
    let types = point.types.iter().map(|declared| TypeDeclaration {
        name: declared.name.to_owned(),
        declaration: declared.declaration.to_owned(),
    });
    Point {
        name: point.name.to_owned(),
        kind: kind(point.kind),
        summary: point.summary.to_owned(),
        text: point.text.to_owned(),
        script: (!point.script.is_empty()).then(|| point.script.to_owned()),
        manifest,
        functions: functions.collect(),
        types: types.collect(),
        errors,
        example,
    }
}

fn kind(kind: Kind) -> PointKind {
    match kind {
        Kind::Contribution => PointKind::Contribution,
        Kind::Handler => PointKind::Handler,
        Kind::Service => PointKind::Service,
    }
}

/// What a function asks of a third-party plugin, by the rule of the core.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// What `[permissions]` of `plugin.toml` has for it, as TOML.
    pub permission: Option<&'static str>,
    /// What else holds for what the call names.
    pub rule: Option<&'static str>,
    /// The code of a call that does not keep to it.
    pub error: Option<ErrorCode>,
}

/// What a rule of the core asks, as `plugin.toml` writes it.
pub fn asked(need: Need) -> Asked {
    let asked = |permission, rule, error| Asked {
        permission,
        rule,
        error: Some(error),
    };
    match need {
        Need::Nothing => Asked::default(),
        Need::Own => asked(
            None,
            Some(
                "what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of \
                 its calls got, its own data",
            ),
            ErrorCode::PermissionsForeignContribution,
        ),
        Need::ReadFiles => asked(
            Some("files = { read = [\"project\"] }"),
            Some(
                "the file is in a place that `files.read` or `files.write` names, by its real path: `\"project\"` \
                 for the files of the project, `{ path = \"~/notes\" }` for a place outside of it",
            ),
            ErrorCode::PermissionsNotGranted,
        ),
        Need::WriteFiles => asked(
            Some("files = { write = [\"project\"] }"),
            Some(
                "the file is in a place that `files.write` names, by its real path: `\"project\"` for the files of \
                 the project, `{ path = \"~/notes\" }` for a place outside of it",
            ),
            ErrorCode::PermissionsNotGranted,
        ),
        Need::Process => asked(
            Some("processes = [\"<the program as the command names it>\"]"),
            Some("a program of the project runs only while the project is trusted"),
            ErrorCode::PermissionsNotGranted,
        ),
        Need::Network => asked(
            Some("network = [\"<the host of the link>\"]"),
            None,
            ErrorCode::PermissionsNotGranted,
        ),
        Need::ReadClipboard => asked(
            Some("clipboard = [\"read\"]"),
            None,
            ErrorCode::PermissionsNotGranted,
        ),
        Need::WriteClipboard => asked(
            Some("clipboard = [\"write\"]"),
            None,
            ErrorCode::PermissionsNotGranted,
        ),
        Need::Secrets => asked(
            Some("secrets = true"),
            None,
            ErrorCode::PermissionsNotGranted,
        ),
        Need::CommandOfOthers => asked(
            Some("commands = [\"<the id of the command>\"]"),
            Some(
                "only for a command of another plugin or of the core: the plugin's own commands and `editor.open-file` \
                 need none",
            ),
            ErrorCode::PermissionsNotGranted,
        ),
        Need::SettingOfOthers => asked(
            None,
            Some(
                "its own settings and the ones of the core; a setting of another plugin is refused",
            ),
            ErrorCode::PermissionsForeignSetting,
        ),
        Need::BuiltInOnly => asked(
            None,
            Some("built-in plugins only: a third-party plugin is refused"),
            ErrorCode::PermissionsNotGranted,
        ),
    }
}

/// The codes of errors of the core that a text names in backticks, in their order of the text.
pub fn codes_in(text: &str) -> Vec<String> {
    let quoted = text.split('`').skip(1).step_by(2);
    let codes = quoted.filter(|word| ErrorCode::ALL.iter().any(|code| code.as_str() == *word));
    codes.map(str::to_owned).collect()
}

/// `contract.unknown-point`, with the names near the one asked for.
fn unknown(name: &str) -> ApiError {
    let shown: String = name.chars().take(64).collect();
    if BUILT_IN_ONLY.contains(&name) {
        return ErrorCode::ContractUnknownPoint.error(
            format!("contract.get: `name` {shown}"),
            format!("{shown} is a point of the contract that only built-in plugins use: a third-party plugin cannot"),
            "a name from contract.list",
            "do what is needed with the points of contract.list",
        );
    }
    let near = near(name);
    let fix = match near.is_empty() {
        true => "call contract.list for the names".to_owned(),
        false => format!(
            "did you mean {}? contract.list has all the names",
            near.join(", ")
        ),
    };
    ErrorCode::ContractUnknownPoint.error(
        format!("contract.get: `name` {shown}"),
        format!("the contract has no extension point {shown}"),
        "a name from contract.list",
        fix,
    )
}

/// The names of points near `name`: the same letters without dashes and case, one that contains the other, or few
/// edits apart; the nearest first, at most five.
pub fn near(name: &str) -> Vec<&'static str> {
    let plain = |text: &str| -> String {
        let letters = text.chars().filter(|c| c.is_ascii_alphanumeric());
        letters.map(|c| c.to_ascii_lowercase()).collect()
    };
    let asked = plain(name);
    if asked.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(usize, &'static str)> = names()
        .filter_map(|point| {
            let candidate = plain(point);
            let distance = edits(&asked, &candidate);
            let contains =
                asked.len() >= 3 && (candidate.contains(&asked) || asked.contains(&candidate));
            (distance <= 3 || contains).then_some((distance, point))
        })
        .collect();
    found.sort();
    found.into_iter().take(5).map(|(_, point)| point).collect()
}

/// The number of edits from one text to another (Levenshtein), on short ASCII names.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let replaced = previous + usize::from(ca != *cb);
            previous = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(previous + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ag6_an_unknown_point_names_the_ones_near_it() {
        let error = get("commandHandler").unwrap_err();
        assert_eq!(error.code, "contract.unknown-point");
        assert!(error.fix.contains("command-handler"), "{}", error.fix);
        let error = get("tool-window-handlr").unwrap_err();
        assert!(error.fix.contains("tool-window-handler"), "{}", error.fix);
        let error = get("vcs").unwrap_err();
        assert!(
            error.message.contains("only built-in plugins"),
            "{}",
            error.message
        );
        let error = get("zzzzzzzzzzzz").unwrap_err();
        assert_eq!(error.fix, "call contract.list for the names");
    }

    #[test]
    fn ag7_the_codes_of_a_text_are_the_codes_of_the_core_in_backticks() {
        assert_eq!(
            codes_in("refused (`permissions.not-granted`), see `documents` and `editor.open-file`"),
            ["permissions.not-granted"]
        );
    }
}

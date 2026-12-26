//! How the server of TypeScript writes the imports it adds and sorts (N25, docs/decisions/0183): the settings of the
//! person or of the project, given to the server as the preferences it knows (`preferences` of the sections of its
//! configuration; the names are the ones of TypeScript 7.0.2).

use serde_json::{Value as Json, json};
use webcyclone_plugin_api::{
    Host,
    manifest::Contribution,
    settings::{Setting, SettingChoice},
    values::{Value, ValueKind},
};

/// The path of an added import: relative or by the mappings of `tsconfig.json`.
pub(crate) const PATHS: &str = "lsp.import-paths";
/// How such a path ends: with a directory, with `index`, with `.js`.
pub(crate) const ENDINGS: &str = "lsp.import-endings";
/// Whether a name that is only a type is added with `type`.
pub(crate) const TYPES: &str = "lsp.import-types";
/// The modules nothing is imported from by itself.
pub(crate) const NOT_FROM: &str = "lsp.import-not-from";
/// Whether a capital letter counts in the order of the names.
pub(crate) const CASE: &str = "lsp.import-order";
/// Where the names with `type` stand among the others.
pub(crate) const TYPE_ORDER: &str = "lsp.import-type-order";

/// The values of a setting with their titles; the first one is what it is without a word of the person.
type Choices = &'static [(&'static str, &'static str)];

/// The settings with a choice: the key, what it is about, the values.
const CHOICES: [(&str, &str, Choices); 4] = [
    (
        PATHS,
        "settings.import-paths",
        &[
            ("shortest", "choices.import-paths.shortest"),
            ("relative", "choices.import-paths.relative"),
            ("project-relative", "choices.import-paths.project-relative"),
            ("non-relative", "choices.import-paths.non-relative"),
        ],
    ),
    (
        ENDINGS,
        "settings.import-endings",
        &[
            ("auto", "choices.import-endings.auto"),
            ("minimal", "choices.import-endings.minimal"),
            ("index", "choices.import-endings.index"),
            ("js", "choices.import-endings.js"),
        ],
    ),
    (
        CASE,
        "settings.import-order",
        &[
            ("auto", "choices.import-order.auto"),
            ("ignore-case", "choices.import-order.ignore-case"),
            ("match-case", "choices.import-order.match-case"),
        ],
    ),
    (
        TYPE_ORDER,
        "settings.import-type-order",
        &[
            ("auto", "choices.import-type-order.auto"),
            ("first", "choices.import-type-order.first"),
            ("last", "choices.import-type-order.last"),
            ("inline", "choices.import-type-order.inline"),
        ],
    ),
];

pub(crate) fn contributions() -> Vec<Contribution> {
    let choices = CHOICES.iter().map(|(key, name, values)| {
        let choices = values.iter().map(|(value, title)| SettingChoice {
            value: Value::Text((*value).to_owned()),
            title_key: (*title).to_owned(),
        });
        setting(
            key,
            ValueKind::Text,
            Value::Text(values[0].0.to_owned()),
            name,
            choices.collect(),
        )
    });
    let types = setting(
        TYPES,
        ValueKind::Boolean,
        Value::Boolean(false),
        "settings.import-types",
        Vec::new(),
    );
    let not_from = setting(
        NOT_FROM,
        ValueKind::Texts,
        Value::Texts(Vec::new()),
        "settings.import-not-from",
        Vec::new(),
    );
    choices.chain([types, not_from]).collect()
}

fn setting(
    key: &str,
    kind: ValueKind,
    default: Value,
    description: &str,
    choices: Vec<SettingChoice>,
) -> Contribution {
    Setting {
        key: key.into(),
        kind,
        default,
        description_key: description.into(),
        choices,
        program: false,
    }
    .into()
}

/// What the settings say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Imports {
    paths: String,
    endings: String,
    types: bool,
    not_from: Vec<String>,
    case: String,
    type_order: String,
}

impl Imports {
    pub(crate) fn of(host: &Host) -> Self {
        let get = |key: &str| host.settings.get(key.into()).ok();
        let text = |key: &str| match get(key) {
            Some(Value::Text(text)) => text,
            _ => String::new(),
        };
        Self {
            paths: text(PATHS),
            endings: text(ENDINGS),
            types: matches!(get(TYPES), Some(Value::Boolean(true))),
            not_from: match get(NOT_FROM) {
                Some(Value::Texts(names)) => names,
                _ => Vec::new(),
            },
            case: text(CASE),
            type_order: text(TYPE_ORDER),
        }
    }

    /// The preferences of the server; a value it does not know is the one it has without a word.
    pub(crate) fn preferences(&self) -> Json {
        let not_from = self.not_from.iter().map(|name| name.trim());
        let not_from = not_from.filter(|name| !name.is_empty()).map(expression);
        json!({
            "importModuleSpecifier": self.paths,
            "importModuleSpecifierEnding": self.endings,
            "preferTypeOnlyAutoImports": self.types,
            "autoImportSpecifierExcludeRegexes": not_from.collect::<Vec<_>>(),
            "organizeImports": {
                "caseSensitivity": match self.case.as_str() {
                    "ignore-case" => "caseInsensitive",
                    "match-case" => "caseSensitive",
                    _ => "auto",
                },
                "typeOrder": self.type_order,
            },
        })
    }
}

/// The expression of exactly this module; `*` is any part of its name.
fn expression(module: &str) -> String {
    let mut expression = String::from("^");
    for character in module.chars() {
        match character {
            '*' => expression.push_str(".*"),
            // `/` would end an expression that is written between slashes.
            '\\' | '^' | '$' | '.' | '|' | '?' | '+' | '(' | ')' | '[' | ']' | '{' | '}' | '/' => {
                expression.push('\\');
                expression.push(character);
            }
            character => expression.push(character),
        }
    }
    expression.push('$');
    expression
}

#[cfg(test)]
mod tests {
    use webcyclone_plugin_api::documents::Indentation;

    use super::*;
    use crate::{
        conversation::{Told, settings},
        style::Style,
    };

    /// N25: the settings are the preferences of the server by its own names; without a word of the person they are the
    /// ones it has itself.
    #[test]
    fn n25_the_style_of_the_imports_is_told_to_the_server() {
        let style = Imports {
            paths: "non-relative".into(),
            endings: "js".into(),
            types: true,
            not_from: vec![
                "rxjs/internal/*".into(),
                " lodash.js ".into(),
                String::new(),
            ],
            case: "match-case".into(),
            type_order: "first".into(),
        };
        let expected = json!({
            "importModuleSpecifier": "non-relative",
            "importModuleSpecifierEnding": "js",
            "preferTypeOnlyAutoImports": true,
            "autoImportSpecifierExcludeRegexes": ["^rxjs\\/internal\\/.*$", "^lodash\\.js$"],
            "organizeImports": {"caseSensitivity": "caseSensitive", "typeOrder": "first"},
        });
        assert_eq!(style.preferences(), expected);
        let ignoring = Imports {
            case: "ignore-case".into(),
            ..Imports::default()
        };
        let order = &ignoring.preferences()["organizeImports"];
        assert_eq!(order["caseSensitivity"], "caseInsensitive");
        let silent = Imports::default().preferences();
        assert_eq!(silent["organizeImports"]["caseSensitivity"], "auto");
        assert_eq!(silent["preferTypeOnlyAutoImports"], false);
    }

    /// N25: every section of TypeScript has them, next to the preferences that were there before.
    #[test]
    fn n25_every_section_has_the_style() {
        let told = Told {
            indentation: Indentation {
                size: 2,
                tabs: false,
            },
            imports: Imports {
                paths: "relative".into(),
                ..Imports::default()
            },
            style: Style {
                quotes: "single".into(),
                semicolons: "remove".into(),
            },
            with_libraries: false,
        };
        let settings = settings(&told);
        for section in ["js/ts", "typescript", "javascript"] {
            let preferences = &settings[section]["preferences"];
            assert_eq!(
                preferences["importModuleSpecifier"], "relative",
                "{section}"
            );
            assert_eq!(preferences["useAliasesForRenames"], false, "{section}");
            // L46: the names that TypeScript 7 reads, not the ones of its API.
            assert_eq!(preferences["quoteStyle"], "single", "{section}");
            let semicolons = &settings[section]["format"]["semicolons"];
            assert_eq!(semicolons, "remove", "{section}");
        }
    }
}

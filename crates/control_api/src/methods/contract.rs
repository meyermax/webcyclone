//! `contract.*`: the extension points of the contract of plugins with their schemas (AG-2). The data is what the
//! generator `crates/plugin_api/bindgen` makes from the WIT files (AR-2), with the permissions of the core and the
//! examples of `docs/agent/examples` (`crate::points`): these types say how the answer looks, not what is in the
//! contract. `contract.get` gives what the page of the point in `docs/agent/points` says, as data.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use webcyclone_core::ErrorCode;

use crate::{
    table::{Example, Kind, Limits, MIB, Runs, Scope, Source, methods},
    types::Nothing,
};

/// The extension points.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ContractListAnswer {
    /// The version of the contract: the `api-version` of `plugin.toml`.
    pub version: String,
    /// In the order of the reference of the contract.
    pub points: Vec<PointSummary>,
}

/// An extension point in a line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PointSummary {
    /// What `contract.get` takes: `command`, `document-handler`, `documents`.
    pub name: String,
    pub kind: PointKind,
    /// The first line of its description.
    pub summary: String,
}

/// How a plugin uses an extension point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PointKind {
    /// A table of `plugin.toml` that declares something: `[[command]]`.
    Contribution,
    /// An interface the plugin implements: the core calls it.
    Handler,
    /// An interface the plugin calls.
    Service,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContractGetInput {
    /// A name from `contract.list`.
    pub name: String,
}

/// An extension point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Point {
    pub name: String,
    pub kind: PointKind,
    pub summary: String,
    /// Its whole description, from the WIT files. A name in it is the one of the contract: `tool-windows.refresh`
    /// is `toolWindows.refresh` in TypeScript, the field `title-key` of a record is `titleKey`.
    pub text: String,
    /// What the code of a plugin names: for a handler its key in the default export (`commandHandler`), for a
    /// service its object in the module `webcyclone:plugin` (`toolWindows`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// For a contribution: its table in `plugin.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<ManifestTable>,
    /// For a handler or a service: its functions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<PointFunction>,
    /// The TypeScript declarations of the types that the functions take and give.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<TypeDeclaration>,
    /// The codes of the errors that the text and the table name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// The smallest working plugin that uses the point, every file of its folder.
    pub example: PluginExample,
}

/// A type of the module `webcyclone:plugin`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TypeDeclaration {
    pub name: String,
    /// As `webcyclone.d.ts` of the SDK declares it, with its documentation.
    pub declaration: String,
}

/// A plugin, file by file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PluginExample {
    /// Its id, which is the name of its folder among the plugins.
    pub id: String,
    /// In the order of their paths.
    pub files: Vec<ExampleFile>,
}

/// A file of a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ExampleFile {
    /// From the folder of the plugin, `/` between the names: `src/main.ts`.
    pub path: String,
    pub text: String,
}

/// A table of `plugin.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ManifestTable {
    /// Its name: `command` is `[[command]]`.
    pub table: String,
    /// The JSON Schema of one entry, with the keys as `plugin.toml` writes them.
    pub schema: serde_json::Value,
}

/// A function of a handler or of a service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PointFunction {
    /// As the TypeScript of a plugin calls it: `openDocuments`.
    pub name: String,
    pub text: String,
    /// Its declaration in `webcyclone.d.ts` of the SDK.
    pub declaration: String,
    /// What `[permissions]` of `plugin.toml` a third-party plugin needs to call it, as TOML; absent when nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    /// What it asks of what the call names beyond a permission: that a contribution or a number is the plugin's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// The codes of the errors it may end with, besides the ones of every call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    /// Whether it throws `ApiError` when it fails: a function of a service that may fail.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub throws: bool,
}

methods! {
    ContractList(Nothing) -> ContractListAnswer {
        name: "contract.list",
        summary: "The extension points of the contract of plugins.",
        text: "The contributions a `plugin.toml` declares, the handlers a plugin implements and the services it \
               calls, for the contract `version`. Take the details of one with `contract.get`; the documentation \
               (`docs.list`) has a page with a working plugin for each.",
        kind: Kind::Read(&[Source::Contract]),
        scope: Scope::Application,
        runs: Runs::Server,
        limits: Limits { output: 256 * crate::table::KIB, ..Limits::SMALL },
        example: Example {
            input: "{}",
            output: r#"{"version":"0.4.1","points":[{"name":"command","kind":"contribution","summary":"A command that Find Action, keys and menus run."}]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }

    ContractGet(ContractGetInput) -> Point {
        name: "contract.get",
        summary: "An extension point: its description, its table of plugin.toml with a schema, its functions.",
        text: "What the page of the point in the documentation says, as data. For a contribution, \
               `manifest.schema` is the JSON Schema of one entry of its table in `plugin.toml`. For a handler or a \
               service, `functions` have their TypeScript declarations, the permission a third-party plugin needs \
               and the codes of their errors, `types` the declarations of the types they use. `example` is a whole \
               working plugin that uses the point. An unknown name is `contract.unknown-point` with the names \
               that are near it.",
        kind: Kind::Read(&[Source::Contract]),
        scope: Scope::Application,
        runs: Runs::Server,
        limits: Limits { output: MIB, ..Limits::SMALL },
        example: Example {
            input: r#"{"name":"command"}"#,
            output: r#"{"name":"command","kind":"contribution","summary":"A command that Find Action, keys and menus run.","text":"A command that Find Action, keys and menus run.","manifest":{"table":"command","schema":{"type":"object","required":["id","title-key"]}},"example":{"id":"author.hello","files":[{"path":"plugin.toml","text":"id = \"author.hello\"\n"}]}}"#,
        },
        errors: &[ErrorCode::ContractUnknownPoint],
        since: "0.1.0",
    }
}

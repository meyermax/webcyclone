//! `app.*`: the process the client talks to.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    table::{Kind, Limits, Runs, Scope, Source, methods},
    types::Nothing,
};

/// The process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AppInfoAnswer {
    /// The id of the process: what `--pid` of `webcyclone ctl` names.
    pub pid: u32,
    /// The version of WebCyclone.
    pub version: String,
    /// The version of the control API: what the reference of the methods is for.
    pub api_version: String,
    /// The version of the contract of plugins: the `api-version` a new plugin writes in its `plugin.toml`.
    pub contract_version: String,
    /// Started with `--safe-mode`: no third-party plugin runs, and only the methods that read answer.
    pub safe_mode: bool,
    /// The roots of the open projects, absolute: what the parameter `project` of a method of a project and
    /// `--project` of `ctl` name.
    pub projects: Vec<String>,
    /// Of `projects`, the ones the person trusts. In a project that is not trusted no third-party plugin runs a
    /// program (`processes.untrusted`), the plugins of the project are not read (`untrusted-project` in
    /// plugins.list), and nothing of the project runs. Only a person trusts a project: ask them. Added in 0.6.0.
    pub trusted: Vec<String>,
}

methods! {
    AppInfo(Nothing) -> AppInfoAnswer {
        name: "app.info",
        summary: "Which WebCyclone process this is: its id, versions, the safe mode and the open projects.",
        text: "Call it first. It answers at once, also while the application is busy. `projects` are the roots to \
               pass as `project` to the methods of a project; when exactly one project is open, `project` may be \
               left out. `trusted` are the projects the person trusts: in one that is not, no plugin runs a program \
               and the plugins of the project are not read — ask the person to trust it when a task needs that; \
               only a person can. `contract_version` is the `api-version` of a new plugin. In `safe_mode` no \
               third-party plugin runs and every method that acts is refused with `control.safe-mode`.",
        kind: Kind::Read(&[Source::Application]),
        scope: Scope::Application,
        runs: Runs::Snapshot,
        limits: Limits { output: 256 * crate::table::KIB, ..Limits::SMALL },
        example: crate::table::Example {
            input: "{}",
            output: r#"{"pid":4242,"version":"0.1.0","api_version":"<API_VERSION>","contract_version":"<CONTRACT_VERSION>","safe_mode":false,"projects":["/Users/me/projects/shop"],"trusted":["/Users/me/projects/shop"]}"#,
        },
        errors: &[],
        since: "0.1.0",
    }
}

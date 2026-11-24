//! A registered plugin.

use std::{sync::Mutex, time::Duration};

use semver::{Comparator, Op, Version, VersionReq};

use crate::{
    api::{self, Handlers, errors::ApiError},
    error::ErrorCode,
    guard::drop_quietly,
    id::{self, PluginId},
    lock,
    point::TrustLevel,
    strings::Strings,
};

/// What the manifest says about a plugin and how much it is trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: PluginId,
    pub version: Version,
    /// The version of the API the plugin is written for.
    pub api_version: Version,
    pub trust: TrustLevel,
}

impl PluginInfo {
    pub(super) fn new(
        id: &str,
        version: &str,
        api_version: &str,
        trust: TrustLevel,
    ) -> Result<Self, ApiError> {
        let place = format!("plugin {id}");
        if !id::is_valid(id) {
            return Err(ErrorCode::PluginInvalidId.error(
                place,
                format!("`{id}` is not an id"),
                "segments joined with dots; a segment is lowercase letters, digits and single dashes",
                "change the id in the manifest, for example `acme.hello`",
            ));
        }
        let parse = |field: &str, text: &str| {
            Version::parse(text).map_err(|error| {
                ErrorCode::PluginInvalidVersion.error(
                    format!("{place}, {field}"),
                    format!("`{text}` is not a version: {error}"),
                    "a semver version such as `0.1.0`",
                    format!("correct `{field}` in the manifest"),
                )
            })
        };
        let version = parse("version", version)?;
        let api_version = parse("api-version", api_version)?;

        let host = Version::parse(api::VERSION).expect("the version of the WIT package is semver");
        if !is_compatible(&api_version, &host) {
            return Err(ErrorCode::PluginIncompatibleApi.error(
                format!("{place}, api-version"),
                format!("the plugin is written for the API {api_version}"),
                format!("a version that the API {host} is compatible with"),
                "update the plugin or the application so that their API versions agree",
            ));
        }
        Ok(Self {
            id: PluginId::new(id),
            version,
            api_version,
            trust,
        })
    }
}

/// Whether a plugin written for the API version `required` works with the version `host` (PL-4):
/// the same rule as Cargo's `^required`.
fn is_compatible(required: &Version, host: &Version) -> bool {
    let compatible = VersionReq {
        comparators: vec![Comparator {
            op: Op::Caret,
            major: required.major,
            minor: Some(required.minor),
            patch: Some(required.patch),
            pre: required.pre.clone(),
        }],
    };
    compatible.matches(host)
}

/// What the calls of the handlers of a plugin cost (PL-18).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginStats {
    /// The calls that ended.
    pub calls: u64,
    /// How many of them ended with an error, a panic or a timeout.
    pub errors: u64,
    /// From the start of each call to its end, so the sum may be longer than the time that passed.
    pub total_time: Duration,
    pub last_error: Option<ApiError>,
}

/// A plugin and what the core keeps about it.
pub(crate) struct PluginRecord {
    pub(crate) info: PluginInfo,
    pub(crate) strings: Strings,
    pub(crate) handlers: Handlers,
    stats: Mutex<PluginStats>,
    /// Closed when the last event the plugin was sent ends.
    pub(crate) last_event: Mutex<Option<async_channel::Receiver<()>>>,
}

impl PluginRecord {
    pub(super) fn new(info: PluginInfo, strings: Strings, handlers: Handlers) -> Self {
        Self {
            info,
            strings,
            handlers,
            stats: Mutex::default(),
            last_event: Mutex::default(),
        }
    }

    pub(super) fn stats(&self) -> PluginStats {
        lock(&self.stats).clone()
    }

    pub(crate) fn count_call(&self, time: Duration, error: Option<&ApiError>) {
        let mut stats = lock(&self.stats);
        stats.calls += 1;
        stats.total_time += time;
        if let Some(error) = error {
            stats.errors += 1;
            stats.last_error = Some(error.clone());
        }
    }
}

impl Drop for PluginRecord {
    fn drop(&mut self) {
        drop_quietly(std::mem::take(&mut self.handlers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pl4_versions_are_compatible_by_semver() {
        let compatible = |required: &str, host: &str| {
            let version = |text| Version::parse(text).expect("a version");
            is_compatible(&version(required), &version(host))
        };
        for (required, host) in [
            ("0.1.0", "0.1.0"),
            ("0.1.0", "0.1.9"),
            ("1.2.0", "1.2.0"),
            ("1.2.0", "1.10.3"),
            ("0.2.0-rc.1", "0.2.0-rc.2"),
            ("0.2.0-rc.1", "0.2.0"),
        ] {
            assert!(compatible(required, host), "{required} with {host}");
        }
        for (required, host) in [
            ("0.1.1", "0.1.0"),
            ("0.1.0", "0.2.0"),
            ("0.2.0", "0.1.0"),
            ("0.0.1", "0.0.2"),
            ("1.2.0", "1.1.9"),
            ("1.2.0", "2.0.0"),
            ("0.1.0", "1.0.0"),
            ("0.2.0", "0.2.0-rc.1"),
        ] {
            assert!(!compatible(required, host), "{required} with {host}");
        }
    }
}

//! Errors of the core (AG-6).

use crate::api::errors::ApiError;

/// The stable codes of the errors the core makes. A plugin returns errors with its own codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorCode {
    PluginInvalidId,
    PluginInvalidVersion,
    PluginIncompatibleApi,
    PluginDuplicate,
    PluginNamespace,
    PluginPanic,
    PluginUnknown,
    PluginMissingHandler,
    ContributionInvalidId,
    ContributionForeignId,
    ContributionDuplicate,
    ContributionTrust,
    ContributionUnknown,
    CommandsDuplicateParameter,
    CommandsInvalidParameter,
    CommandsUnknown,
    CommandsInvalidArguments,
    SettingsDefaultKind,
    SettingsUnknown,
    ToolWindowsUnknown,
    ToolWindowsWrongContent,
    ProjectInvalidRoot,
    ProjectInvalidPath,
    ProjectOutsideRoot,
    ProjectNotFound,
    ProjectNotADirectory,
    ProjectAccessDenied,
    ProjectUnreadable,
    StringsInvalidResource,
    StringsMissingText,
    CallTimeout,
    CallBusy,
    CallPanic,
    CallCancelled,
    PathsNoConfigDirectory,
    SettingsWrongKind,
    SettingsInvalidFile,
    SettingsUnreadableFile,
    SettingsUnwritableFile,
    SettingsConflict,
    SettingsNoFile,
    ConditionsSyntax,
    CommandsUnavailable,
    KeymapInvalidKeys,
    KeymapInvalidFile,
    KeymapUnreadableFile,
    KeymapNotAnAction,
}

impl ErrorCode {
    pub const ALL: [Self; 47] = [
        Self::PluginInvalidId,
        Self::PluginInvalidVersion,
        Self::PluginIncompatibleApi,
        Self::PluginDuplicate,
        Self::PluginNamespace,
        Self::PluginPanic,
        Self::PluginUnknown,
        Self::PluginMissingHandler,
        Self::ContributionInvalidId,
        Self::ContributionForeignId,
        Self::ContributionDuplicate,
        Self::ContributionTrust,
        Self::ContributionUnknown,
        Self::CommandsDuplicateParameter,
        Self::CommandsInvalidParameter,
        Self::CommandsUnknown,
        Self::CommandsInvalidArguments,
        Self::SettingsDefaultKind,
        Self::SettingsUnknown,
        Self::ToolWindowsUnknown,
        Self::ToolWindowsWrongContent,
        Self::ProjectInvalidRoot,
        Self::ProjectInvalidPath,
        Self::ProjectOutsideRoot,
        Self::ProjectNotFound,
        Self::ProjectNotADirectory,
        Self::ProjectAccessDenied,
        Self::ProjectUnreadable,
        Self::StringsInvalidResource,
        Self::StringsMissingText,
        Self::CallTimeout,
        Self::CallBusy,
        Self::CallPanic,
        Self::CallCancelled,
        Self::PathsNoConfigDirectory,
        Self::SettingsWrongKind,
        Self::SettingsInvalidFile,
        Self::SettingsUnreadableFile,
        Self::SettingsUnwritableFile,
        Self::SettingsConflict,
        Self::SettingsNoFile,
        Self::ConditionsSyntax,
        Self::CommandsUnavailable,
        Self::KeymapInvalidKeys,
        Self::KeymapInvalidFile,
        Self::KeymapUnreadableFile,
        Self::KeymapNotAnAction,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PluginInvalidId => "plugin.invalid-id",
            Self::PluginInvalidVersion => "plugin.invalid-version",
            Self::PluginIncompatibleApi => "plugin.incompatible-api",
            Self::PluginDuplicate => "plugin.duplicate",
            Self::PluginNamespace => "plugin.namespace",
            Self::PluginPanic => "plugin.panic",
            Self::PluginUnknown => "plugin.unknown",
            Self::PluginMissingHandler => "plugin.missing-handler",
            Self::ContributionInvalidId => "contribution.invalid-id",
            Self::ContributionForeignId => "contribution.foreign-id",
            Self::ContributionDuplicate => "contribution.duplicate",
            Self::ContributionTrust => "contribution.trust",
            Self::ContributionUnknown => "contribution.unknown",
            Self::CommandsDuplicateParameter => "commands.duplicate-parameter",
            Self::CommandsInvalidParameter => "commands.invalid-parameter",
            Self::CommandsUnknown => "commands.unknown",
            Self::CommandsInvalidArguments => "commands.invalid-arguments",
            Self::SettingsDefaultKind => "settings.default-kind",
            Self::SettingsUnknown => "settings.unknown",
            Self::ToolWindowsUnknown => "tool-windows.unknown",
            Self::ToolWindowsWrongContent => "tool-windows.wrong-content",
            Self::ProjectInvalidRoot => "project.invalid-root",
            Self::ProjectInvalidPath => "project.invalid-path",
            Self::ProjectOutsideRoot => "project.outside-root",
            Self::ProjectNotFound => "project.not-found",
            Self::ProjectNotADirectory => "project.not-a-directory",
            Self::ProjectAccessDenied => "project.access-denied",
            Self::ProjectUnreadable => "project.unreadable",
            Self::StringsInvalidResource => "strings.invalid-resource",
            Self::StringsMissingText => "strings.missing-text",
            Self::CallTimeout => "call.timeout",
            Self::CallBusy => "call.busy",
            Self::CallPanic => "call.panic",
            Self::CallCancelled => "call.cancelled",
            Self::PathsNoConfigDirectory => "paths.no-config-directory",
            Self::SettingsWrongKind => "settings.wrong-kind",
            Self::SettingsInvalidFile => "settings.invalid-file",
            Self::SettingsUnreadableFile => "settings.unreadable-file",
            Self::SettingsUnwritableFile => "settings.unwritable-file",
            Self::SettingsConflict => "settings.conflict",
            Self::SettingsNoFile => "settings.no-file",
            Self::ConditionsSyntax => "conditions.syntax",
            Self::CommandsUnavailable => "commands.unavailable",
            Self::KeymapInvalidKeys => "keymap.invalid-keys",
            Self::KeymapInvalidFile => "keymap.invalid-file",
            Self::KeymapUnreadableFile => "keymap.unreadable-file",
            Self::KeymapNotAnAction => "keymap.not-an-action",
        }
    }

    /// An error with this code. `place`: where; `message`: what happened; `expected`: what should have
    /// been there; `fix`: what to do.
    pub fn error(
        self,
        place: impl Into<String>,
        message: impl Into<String>,
        expected: impl Into<String>,
        fix: impl Into<String>,
    ) -> ApiError {
        ApiError {
            code: self.as_str().to_owned(),
            place: place.into(),
            message: message.into(),
            expected: expected.into(),
            fix: fix.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::ErrorCode;
    use crate::id;

    #[test]
    fn ag6_codes_are_unique_and_look_like_area_and_reason() {
        let codes: BTreeSet<_> = ErrorCode::ALL.iter().map(|code| code.as_str()).collect();
        assert_eq!(codes.len(), ErrorCode::ALL.len());
        for code in codes {
            assert!(id::is_valid(code), "{code}");
            assert_eq!(code.split('.').count(), 2, "{code}");
        }
    }
}
